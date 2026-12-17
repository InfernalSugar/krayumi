//! Bug reports: the header's bug button sends one to the website, which files it as a GitHub
//! issue (the website's `lib/server/bug-report.ts`: the app holds no GitHub token) and tells
//! the owner.
//!
//! - **Only when asked:** nothing is sent unless the person presses Send. What's sent is
//!   what they typed, plus the app's details (version, system, desktop, screen size, the
//!   workspace and tool) only if they leave "Include the app's details" on; never a project,
//!   a file path, a name or an email. The issue is public, and the window says so.
//! - **The log, only if attached:** "Attach the app's log" (off unless turned on) adds the
//!   newest of this run's and the last run's log (`crate::applog`), shown in the window
//!   before it goes, cut to what the website takes ([`fit`]).
//! - **Offline:** a report that can't reach the website (no connection, the site down, too
//!   many at once) is kept in the app's state folder (`bug-reports/`) and sent again, a
//!   little after the next start ([`send_kept_later`]). A report the website refuses (too
//!   short, too long) isn't kept: the window says why.
//! - **Priority for subscribers** (S17-T11, #565): with a linked account whose subscription
//!   pass is good ([`crate::subscription::current`]), the report goes with the link's token, so
//!   the website labels it priority and says so; it says so here too. Nothing about the account
//!   goes in the public issue, and without a subscription no token is sent at all.
//! - `KRAYUMI_BUG_URL` points it at another site (checks, a local website).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Where reports go.
pub const REPORT_URL: &str = "https://krayumi.com/api/bug-report";
/// The longest title and text the website takes (its `MAX_TITLE`, `MAX_TEXT`).
pub const MAX_TITLE: usize = 120;
pub const MAX_TEXT: usize = 6000;
/// The shortest title and description it takes.
pub const MIN_LEN: usize = 3;
/// The biggest request the website takes, bytes (its `MAX_BODY`), less a margin.
pub const MAX_SENT: usize = 23_000;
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
    pub steps: String,
    /// the app's details (empty when the person left them out)
    pub app: BTreeMap<String, String>,
    /// the app's log, this run's and the one before (`crate::applog::for_report`): only when
    /// the person attached it
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub log: String,
}

impl Report {
    /// Whether it's ready to send: a title and what happened, within the website's limits.
    pub fn ready(&self) -> Result<(), &'static str> {
        let (t, w) = (self.title.trim(), self.what.trim());
        if t.chars().count() < MIN_LEN {
            Err("Give it a short title.")
        } else if w.chars().count() < MIN_LEN {
            Err("Say what happened.")
        } else if t.chars().count() > MAX_TITLE {
            Err("The title is too long.")
        } else if w.chars().count() > MAX_TEXT || self.steps.chars().count() > MAX_TEXT {
            Err("That's too long to send: shorten it a little.")
        } else {
            Ok(())
        }
    }
}

/// The report with as much of its log as the website takes (the oldest lines left out
/// first), so a long log never stops it going.
pub fn fit(mut r: Report) -> Report {
    let size = |r: &Report| serde_json::to_vec(r).map_or(usize::MAX, |v| v.len());
    while !r.log.is_empty() && size(&r) > MAX_SENT {
        let over = size(&r) - MAX_SENT;
        // (whole lines, at least as many bytes as it's over; escaping only adds to a line)
        let mut cut = 0;
        for l in r.log.split_inclusive('\n') {
            cut += l.len();
            if cut >= over {
                break;
            }
        }
        r.log.drain(..cut.min(r.log.len()));
    }
    r
}

/// How a report went.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// filed as this issue (`priority`: as a subscriber's, labelled priority)
    Filed {
        number: u64,
        url: String,
        priority: bool,
    },
    /// couldn't reach the website: kept, sent again later
    Kept,
    /// the website said no (why): not kept
    Refused(String),
}

/// The app's details, as the report shows them: this build, the system, the desktop, the
/// window's size and what the person was doing.
pub fn details(workspace: &str, tool: &str, screen: (f32, f32)) -> BTreeMap<String, String> {
    let mut d = BTreeMap::new();
    d.insert("app".into(), "Krayumi (native beta)".into());
    d.insert(
        "version".into(),
        format!("Krayumi {}", crate::update::VERSION),
    );
    d.insert("platform".into(), crate::update::PLATFORM.into());
    if let Some(os) = os_name() {
        d.insert("os".into(), os);
    }
    let desktop = [
        std::env::var("XDG_CURRENT_DESKTOP").ok(),
        std::env::var("XDG_SESSION_TYPE").ok(),
    ]
    .into_iter()
    .flatten()
    .filter(|v| !v.is_empty())
    .collect::<Vec<_>>()
    .join(", ");
    if !desktop.is_empty() {
        d.insert("desktop".into(), desktop);
    }
    d.insert(
        "screen".into(),
        format!("{} × {} (window)", screen.0.round(), screen.1.round()),
    );
    d.insert("workspace".into(), workspace.into());
    d.insert("tool".into(), tool.into());
    d
}

/// The system's name (`/etc/os-release`'s PRETTY_NAME).
fn os_name() -> Option<String> {
    let text = std::fs::read_to_string("/etc/os-release").ok()?;
    text.lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))
        .map(|v| v.trim().trim_matches('"').to_string())
        .filter(|v| !v.is_empty())
}

/// Sends `r` to `url` and waits for the answer (call it off the window's thread). A report
/// that couldn't get there is kept for later.
pub fn send(url: &str, r: &Report) -> Outcome {
    let outcome = post(url, r);
    if outcome == Outcome::Kept && keep(r).is_err() {
        return Outcome::Refused(
            "You're offline, and it couldn't be kept to send later. Try again when you're online."
                .into(),
        );
    }
    outcome
}

/// The linked account's token, when its subscription pass is good (a subscriber's report goes
/// with it, for priority support); otherwise none is sent.
pub fn priority_token() -> Option<String> {
    crate::subscription::current()?;
    crate::community::load_account().map(|a| a.token)
}

/// Posts `r` to `url`: the website's answer (Kept: it couldn't get there).
fn post(url: &str, r: &Report) -> Outcome {
    post_with(url, r, priority_token().as_deref())
}

/// [`post`] with the token given (none: sent as anyone's).
fn post_with(url: &str, r: &Report, token: Option<&str>) -> Outcome {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent(concat!("Krayumi/", env!("CARGO_PKG_VERSION")))
        .http_status_as_error(false)
        .build()
        .into();
    let mut req = agent.post(url);
    if let Some(t) = token {
        req = req.header("authorization", &format!("Bearer {t}"));
    }
    match req.send_json(r) {
        Err(_) => Outcome::Kept,
        Ok(mut res) => {
            let status = res.status().as_u16();
            if (200..300).contains(&status) {
                #[derive(Deserialize)]
                struct Filed {
                    number: u64,
                    url: String,
                    #[serde(default)]
                    priority: bool,
                }
                match res
                    .body_mut()
                    .with_config()
                    .limit(1 << 16)
                    .read_json::<Filed>()
                {
                    Ok(f) => Outcome::Filed {
                        number: f.number,
                        url: f.url,
                        priority: f.priority,
                    },
                    // (it was taken, whatever the answer looked like)
                    Err(_) => Outcome::Filed {
                        number: 0,
                        url: String::new(),
                        priority: false,
                    },
                }
            } else if status == 429 || status >= 500 {
                // busy, down or not set up yet: try again later
                Outcome::Kept
            } else {
                let why = res
                    .body_mut()
                    .with_config()
                    .limit(1 << 12)
                    .read_to_string()
                    .ok()
                    .and_then(|b| {
                        serde_json::from_str::<serde_json::Value>(&b)
                            .ok()
                            .and_then(|v| v["message"].as_str().map(str::to_string))
                    })
                    .unwrap_or_else(|| format!("The website refused it ({status})."));
                Outcome::Refused(why)
            }
        }
    }
}

/// Where reports waiting to be sent are kept.
pub fn kept_dir() -> PathBuf {
    crate::paths::state_dir().join("bug-reports")
}

/// Keeps `r` to send later.
pub fn keep(r: &Report) -> std::io::Result<PathBuf> {
    let dir = kept_dir();
    std::fs::create_dir_all(&dir)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let path = dir.join(format!("{stamp}.json"));
    std::fs::write(&path, serde_json::to_vec_pretty(r).unwrap_or_default())?;
    Ok(path)
}

/// The reports waiting, oldest first.
pub fn kept() -> Vec<(PathBuf, Report)> {
    let Ok(rd) = std::fs::read_dir(kept_dir()) else {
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
/// Returns how many were filed.
pub fn send_kept(url: &str) -> usize {
    let mut filed = 0;
    for (path, r) in kept() {
        // (let go of only once it's filed or refused: still offline, it stays as it is)
        match post(url, &r) {
            Outcome::Filed { .. } => {
                filed += 1;
                let _ = std::fs::remove_file(&path);
            }
            Outcome::Refused(_) => {
                let _ = std::fs::remove_file(&path);
            }
            // still offline: no use trying the others now
            Outcome::Kept => break,
        }
    }
    filed
}

/// A little after the start, sends the kept reports again (on a thread of its own).
pub fn send_kept_later() {
    if kept().is_empty() {
        return;
    }
    let url = report_url();
    let _ = std::thread::Builder::new()
        .name("bug-reports".into())
        .spawn(move || {
            std::thread::sleep(RETRY_AFTER);
            send_kept(&url);
        });
}

/// A report on its way: [`Sending::outcome`] once the website has answered.
#[derive(Debug, Clone)]
pub struct Sending {
    /// (shared: the shell's state is cloned for checks and screenshots)
    rx: std::sync::Arc<std::sync::Mutex<mpsc::Receiver<Outcome>>>,
}

impl Sending {
    /// Sends `r` on a thread of its own, with `how` (the network, or a check's stand-in).
    pub fn start(r: Report, how: fn(&str, &Report) -> Outcome) -> Sending {
        let (tx, rx) = mpsc::channel();
        let url = report_url();
        let _ = std::thread::Builder::new()
            .name("bug-report".into())
            .spawn(move || {
                let _ = tx.send(how(&url, &r));
            });
        Sending {
            rx: std::sync::Arc::new(std::sync::Mutex::new(rx)),
        }
    }

    /// The answer, once there is one.
    pub fn outcome(&self) -> Option<Outcome> {
        self.rx.lock().ok()?.try_recv().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    fn report() -> Report {
        Report {
            title: "Undo lost my stroke".into(),
            what: "I drew a line and pressed undo twice.".into(),
            steps: String::new(),
            app: details("Draw", "Brush", (1440.0, 900.0)),
            log: String::new(),
        }
    }

    #[test]
    fn the_log_goes_only_when_attached() {
        let r = report();
        let sent = serde_json::to_string(&r).unwrap();
        assert!(!sent.contains("\"log\""), "{sent}");
        let with = Report {
            log: "    1.0 s  WARN   slow frames".into(),
            ..report()
        };
        let sent = serde_json::to_string(&with).unwrap();
        assert!(
            sent.contains("\"log\":\"    1.0 s  WARN   slow frames\""),
            "{sent}"
        );
        // (too long for the website: the oldest lines go, the newest stay)
        let long = Report {
            log: (0..3000)
                .map(|i| format!("{i:>5} WARN \"something\" failed\n"))
                .collect(),
            ..report()
        };
        let fitted = fit(long);
        assert!(serde_json::to_vec(&fitted).unwrap().len() <= MAX_SENT);
        assert!(fitted.log.ends_with(" 2999 WARN \"something\" failed\n"));
        assert!(fitted.log.starts_with(' ') || fitted.log.starts_with(char::is_numeric));
        // (a report kept before there was a log reads as one without)
        let old: Report =
            serde_json::from_str(r#"{"title":"t","what":"w","steps":"","app":{}}"#).unwrap();
        assert!(old.log.is_empty());
    }

    /// A one-request website on localhost answering `status` with `body`; returns its
    /// address and what it was sent.
    fn website(status: u16, body: &'static str) -> (String, mpsc::Receiver<String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/api/bug-report", l.local_addr().unwrap());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut len = 0;
            loop {
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap();
                }
                if line == "\r\n" {
                    break;
                }
            }
            let mut got = vec![0; len];
            r.read_exact(&mut got).unwrap();
            let _ = tx.send(String::from_utf8(got).unwrap());
            write!(
                s,
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        (url, rx)
    }

    /// A subscriber's report goes with the link's token (and only then), and the website's
    /// "priority" comes back to say so (S17-T11).
    #[test]
    fn a_subscribers_report_goes_with_its_token_and_comes_back_priority() {
        let site = |body: &'static str| {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/api/bug-report", l.local_addr().unwrap());
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let (mut s, _) = l.accept().unwrap();
                let mut r = BufReader::new(s.try_clone().unwrap());
                let (mut len, mut auth) = (0, String::new());
                loop {
                    let mut line = String::new();
                    r.read_line(&mut line).unwrap();
                    let low = line.to_ascii_lowercase();
                    if let Some(v) = low.strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap();
                    }
                    if low.starts_with("authorization:") {
                        auth = line.trim().to_string();
                    }
                    if line == "\r\n" {
                        break;
                    }
                }
                let mut got = vec![0; len];
                r.read_exact(&mut got).unwrap();
                let _ = tx.send(auth);
                write!(
                    s,
                    "HTTP/1.1 200 X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            });
            (url, rx)
        };
        let (url, auth) = site(r#"{"ok":true,"priority":true,"number":9,"url":"u"}"#);
        assert_eq!(
            post_with(&url, &report(), Some("tok-123")),
            Outcome::Filed {
                number: 9,
                url: "u".into(),
                priority: true
            }
        );
        assert!(auth.recv().unwrap().ends_with("Bearer tok-123"));
        // no subscription: no token at all
        let (url, auth) = site(r#"{"ok":true,"number":10,"url":"u"}"#);
        assert!(matches!(
            post_with(&url, &report(), None),
            Outcome::Filed {
                priority: false,
                ..
            }
        ));
        assert_eq!(auth.recv().unwrap(), "");
    }

    #[test]
    fn a_report_needs_a_title_and_what_happened() {
        let mut r = report();
        assert!(r.ready().is_ok());
        r.title = "hi".into();
        assert!(r.ready().is_err());
        r.title = "x".repeat(MAX_TITLE + 1);
        assert!(r.ready().is_err());
        r.title = "Fine title".into();
        r.what = "  ".into();
        assert!(r.ready().is_err());
    }

    #[test]
    fn the_details_name_the_build_and_nothing_private() {
        let d = details("Animate", "Eraser", (1920.0, 1080.0));
        assert_eq!(d["version"], format!("Krayumi {}", crate::update::VERSION));
        assert_eq!(d["workspace"], "Animate");
        assert_eq!(d["screen"], "1920 × 1080 (window)");
        let all = format!("{d:?}");
        if let Ok(home) = std::env::var("HOME") {
            assert!(!all.contains(&home), "no paths: {all}");
        }
        // only the fields the website takes
        for k in d.keys() {
            assert!(
                [
                    "app",
                    "version",
                    "platform",
                    "os",
                    "desktop",
                    "gpu",
                    "screen",
                    "workspace",
                    "tool"
                ]
                .contains(&k.as_str()),
                "{k}"
            );
        }
    }

    #[test]
    fn filed_refused_and_kept() {
        let home = tempdir();
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = Some(home.clone()));
        // filed: the website's answer names the issue
        let (url, got) = website(
            200,
            r#"{"ok":true,"number":512,"url":"https://github.com/o/r/issues/512"}"#,
        );
        assert_eq!(
            send(&url, &report()),
            Outcome::Filed {
                number: 512,
                url: "https://github.com/o/r/issues/512".into(),
                priority: false
            }
        );
        let sent: Report = serde_json::from_str(&got.recv().unwrap()).unwrap();
        assert_eq!(sent, report());
        assert!(kept().is_empty());
        // refused: the website's reason, not kept
        let (url, _) = website(
            400,
            r#"{"message":"A report needs a title and what happened"}"#,
        );
        assert_eq!(
            send(&url, &report()),
            Outcome::Refused("A report needs a title and what happened".into())
        );
        assert!(kept().is_empty());
        // the website not set up yet (503): kept
        let (url, _) = website(503, r#"{"message":"Bug reports are not set up"}"#);
        assert_eq!(send(&url, &report()), Outcome::Kept);
        assert_eq!(kept().len(), 1);
        // nothing listening: kept too
        let dead = {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}/api/bug-report", l.local_addr().unwrap())
        };
        assert_eq!(send(&dead, &report()), Outcome::Kept);
        assert_eq!(kept().len(), 2);
        // later, online again: both go, and none are left
        let (url1, _) = website(200, r#"{"ok":true,"number":1,"url":"u"}"#);
        let n = send_kept(&url1);
        assert_eq!(n, 1, "the first went");
        let (url2, _) = website(200, r#"{"ok":true,"number":2,"url":"u"}"#);
        assert_eq!(send_kept(&url2), 1);
        assert!(kept().is_empty());
        crate::paths::TEST_HOME.with(|h| *h.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(home);
    }

    fn tempdir() -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "krayumi-bug-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }
}
