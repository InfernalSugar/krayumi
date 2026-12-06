//! The optional AI critique for Check my drawing (S15-T01, ADR-0016). Off unless the person
//! turns it on in Settings › Drawing checks, and then it uses *their* account:
//!
//! - **ChatGPT (Codex app):** their ChatGPT subscription through OpenAI's own Codex app
//!   (`codex`), installed and signed in by them (`codex login`). We run it in its read-only
//!   sandbox (it can't change a file) in a private temporary folder holding only the
//!   picture, and ask it to look only at that.
//! - **OpenAI API key** (or any service that speaks OpenAI's chat API, at an address they
//!   give).
//! - **Claude API key** (Anthropic's Messages API).
//!
//! The picture (shrunk to [`SIDE`]) and the canvas size go to that service and nowhere else
//! (no project or layer names: text from someone else's file never reaches the AI); the
//! answer comes back as JSON in the shape of [`SCHEMA`]. Each service's key is kept in its
//! own field of a file in the config folder (`ai.json`, readable by the person only), never
//! in the settings or a project, and only ever sent to that service.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// The longest side of the picture sent.
pub const SIDE: u32 = 1568;
/// How long an answer may take.
const TIMEOUT: Duration = Duration::from_secs(180);

/// Which service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    #[default]
    Codex,
    OpenAi,
    Claude,
}

impl Provider {
    pub const ALL: [Provider; 3] = [Provider::Codex, Provider::OpenAi, Provider::Claude];

    pub fn name(self) -> &'static str {
        match self {
            Provider::Codex => "ChatGPT (Codex app)",
            Provider::OpenAi => "OpenAI API key",
            Provider::Claude => "Claude API key",
        }
    }

    /// The model asked for when none is set ("" for Codex: its own default).
    pub fn default_model(self) -> &'static str {
        match self {
            Provider::Codex => "",
            Provider::OpenAi => "gpt-5",
            Provider::Claude => "claude-opus-5-5",
        }
    }
}

/// The AI settings, `ai.json` in the config folder.
#[derive(Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AiSettings {
    pub provider: Provider,
    /// empty: the provider's default
    pub model: String,
    /// each service's own key (one is never sent to another)
    pub openai_key: String,
    pub claude_key: String,
    /// OpenAI-compatible services: their address (empty: OpenAI's); `https://` only, or
    /// `http://` to this computer
    pub base_url: String,
}

/// (keys never printed)
impl std::fmt::Debug for AiSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AiSettings")
            .field("provider", &self.provider)
            .field("model", &self.model)
            .field("openai_key", &masked(&self.openai_key))
            .field("claude_key", &masked(&self.claude_key))
            .field("base_url", &self.base_url)
            .finish()
    }
}

impl AiSettings {
    /// The key of the service chosen ("" for Codex).
    pub fn key(&self) -> &str {
        match self.provider {
            Provider::Codex => "",
            Provider::OpenAi => self.openai_key.trim(),
            Provider::Claude => self.claude_key.trim(),
        }
    }

    /// The chosen service's key set to `k`.
    pub fn set_key(&mut self, k: &str) {
        match self.provider {
            Provider::Codex => {}
            Provider::OpenAi => self.openai_key = k.trim().to_string(),
            Provider::Claude => self.claude_key = k.trim().to_string(),
        }
    }

    pub fn model(&self) -> String {
        let m = self.model.trim();
        if m.is_empty() {
            self.provider.default_model().to_string()
        } else {
            m.to_string()
        }
    }

    /// Whether it has what it needs to ask (a key, for the API services).
    pub fn ready(&self) -> bool {
        match self.provider {
            Provider::Codex => true,
            Provider::OpenAi => !self.key().is_empty() && address_ok(&self.base_url),
            Provider::Claude => !self.key().is_empty(),
        }
    }
}

/// Whether an OpenAI-compatible address is safe to send a key to: empty (OpenAI's own),
/// `https://…`, or `http://` to this computer.
pub fn address_ok(url: &str) -> bool {
    let u = url.trim().to_lowercase();
    if u.is_empty() || u.starts_with("https://") {
        return true;
    }
    let Some(rest) = u.strip_prefix("http://") else {
        return false;
    };
    let host = rest.split(['/', ':']).next().unwrap_or("");
    matches!(host, "localhost" | "127.0.0.1" | "[::1]")
}

fn file() -> PathBuf {
    crate::paths::config_dir().join("ai.json")
}

/// The AI settings kept (defaults when there are none).
pub fn load() -> AiSettings {
    std::fs::read(file())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Keeps the AI settings, readable by the person only.
pub fn save(a: &AiSettings) -> Result<(), String> {
    let path = file();
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let bytes = serde_json::to_vec_pretty(a).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.part");
    {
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
        f.and_then(|mut f| f.write_all(&bytes))
            .map_err(|e| e.to_string())?;
    }
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

/// A key shown safely: its last four characters.
pub fn masked(key: &str) -> String {
    let k = key.trim();
    if k.is_empty() {
        return String::new();
    }
    let tail: String = k
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("•••• {tail}")
}

/// One thing to fix, as the AI said it; where (fractions of the picture), if it said.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AiFix {
    pub title: String,
    pub tip: String,
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    #[serde(default)]
    pub r: f32,
}

/// The AI's critique.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AiReport {
    pub summary: String,
    #[serde(default)]
    pub praise: Vec<String>,
    #[serde(default)]
    pub fixes: Vec<AiFix>,
}

/// The answer's shape (every field required, as strict JSON schemas want).
pub const SCHEMA: &str = r#"{
  "type": "object",
  "additionalProperties": false,
  "required": ["summary", "praise", "fixes"],
  "properties": {
    "summary": {"type": "string"},
    "praise": {"type": "array", "items": {"type": "string"}},
    "fixes": {
      "type": "array",
      "items": {
        "type": "object",
        "additionalProperties": false,
        "required": ["title", "tip", "x", "y", "r"],
        "properties": {
          "title": {"type": "string"},
          "tip": {"type": "string"},
          "x": {"type": "number"},
          "y": {"type": "number"},
          "r": {"type": "number"}
        }
      }
    }
  }
}"#;

const SYSTEM: &str = "You are a warm, exact drawing teacher looking at a student's own \
drawing (there is no reference to copy). Judge it as art: construction, proportion, \
perspective, line quality, values, colour, composition, readability. Be specific to this \
picture, never generic, and kind: the student should want to keep drawing.";

/// What's asked, with what the app knows of the drawing (only numbers: no text from the
/// project).
pub fn prompt(context: &str) -> String {
    format!(
        "Critique this drawing. Give: a one or two sentence summary; up to three things done \
         well (praise); and up to five fixes, most important first, each with a short title, \
         a concrete tip the student can act on in their next attempt, and where it is as x \
         and y from 0 to 1 across and down the picture with r the size of the area (0 to 1). \
         Use x = y = r = -1 for a fix about the whole picture. Look only at the attached \
         picture: don't open or read any other file. Answer only with JSON in the schema \
         given.{}",
        if context.trim().is_empty() {
            String::new()
        } else {
            format!("\n\nAbout the drawing: {context}")
        }
    )
}

/// A picture (straight RGBA8) shrunk to [`SIDE`] and made a PNG, on white.
pub fn png_of(w: u32, h: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let img = image::RgbaImage::from_raw(w, h, rgba.to_vec()).ok_or("the picture's size")?;
    let k = (w.max(h) as f32 / SIDE as f32).max(1.0);
    let (tw, th) = (
        ((w as f32 / k).round() as u32).max(1),
        ((h as f32 / k).round() as u32).max(1),
    );
    let img = if k > 1.0 {
        image::imageops::resize(&img, tw, th, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    // (on white paper, as the canvas shows it)
    let mut rgb = image::RgbImage::new(img.width(), img.height());
    for (p, q) in img.pixels().zip(rgb.pixels_mut()) {
        let a = p[3] as u32;
        *q = image::Rgb([0, 1, 2].map(|c| ((p[c] as u32 * a + 255 * (255 - a)) / 255) as u8));
    }
    let mut out = std::io::Cursor::new(Vec::new());
    rgb.write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// Asks the service chosen for a critique of `png` (blocking: run it on a thread).
pub fn critique(a: &AiSettings, png: &[u8], context: &str) -> Result<AiReport, String> {
    let text = match a.provider {
        Provider::Codex => ask_codex(a, png, context)?,
        Provider::OpenAi => ask_openai(a, png, context)?,
        Provider::Claude => ask_claude(a, png, context)?,
    };
    parse(&text)
}

/// The answer's JSON (also when it's wrapped in a code fence or has words around it).
pub fn parse(text: &str) -> Result<AiReport, String> {
    let t = text.trim();
    let start = t.find('{').ok_or("the answer had no critique in it")?;
    let end = t.rfind('}').ok_or("the answer had no critique in it")?;
    let mut r: AiReport = serde_json::from_str(&t[start..=end])
        .map_err(|e| format!("the answer wasn't a critique ({e})"))?;
    r.praise.truncate(5);
    r.fixes.truncate(8);
    for f in &mut r.fixes {
        // (outside the picture: about the whole of it)
        if !(0.0..=1.0).contains(&f.x) || !(0.0..=1.0).contains(&f.y) || f.r <= 0.0 {
            f.x = -1.0;
            f.y = -1.0;
            f.r = -1.0;
        } else {
            f.r = f.r.clamp(0.02, 0.5);
        }
    }
    Ok(r)
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .user_agent(concat!("Krayumi/", env!("CARGO_PKG_VERSION")))
        .http_status_as_error(false)
        .build()
        .into()
}

/// A service's answer: its body, or why not (its own message, if it gave one).
fn send(
    req: ureq::RequestBuilder<ureq::typestate::WithBody>,
    body: &serde_json::Value,
) -> Result<serde_json::Value, String> {
    let mut res = req
        .send_json(body)
        .map_err(|e| format!("couldn't reach it ({e})"))?;
    let status = res.status().as_u16();
    let v: serde_json::Value = res
        .body_mut()
        .with_config()
        .limit(8 << 20)
        .read_json()
        .unwrap_or(serde_json::Value::Null);
    if !(200..300).contains(&status) {
        let msg = v["error"]["message"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| format!("it answered {status}"));
        return Err(match status {
            401 | 403 => format!("the key was refused: {msg}"),
            429 => format!("too many requests or no credit left: {msg}"),
            _ => msg,
        });
    }
    Ok(v)
}

fn b64(png: &[u8]) -> String {
    data_encoding::BASE64.encode(png)
}

fn schema() -> serde_json::Value {
    serde_json::from_str(SCHEMA).unwrap_or_default()
}

/// OpenAI's chat completions (or a service that speaks it).
pub fn openai_body(a: &AiSettings, png: &[u8], context: &str) -> serde_json::Value {
    serde_json::json!({
        "model": a.model(),
        "messages": [
            {"role": "system", "content": SYSTEM},
            {"role": "user", "content": [
                {"type": "text", "text": prompt(context)},
                {"type": "image_url", "image_url": {"url": format!("data:image/png;base64,{}", b64(png))}}
            ]}
        ],
        "response_format": {
            "type": "json_schema",
            "json_schema": {"name": "critique", "strict": true, "schema": schema()}
        }
    })
}

fn ask_openai(a: &AiSettings, png: &[u8], context: &str) -> Result<String, String> {
    if !address_ok(&a.base_url) {
        return Err("the address must start with https:// (or be http:// to this computer)".into());
    }
    let base = a.base_url.trim().trim_end_matches('/');
    let base = if base.is_empty() {
        "https://api.openai.com/v1"
    } else {
        base
    };
    let url = format!("{base}/chat/completions");
    let v = send(
        agent()
            .post(&url)
            .header("Authorization", &format!("Bearer {}", a.key())),
        &openai_body(a, png, context),
    )?;
    if let Some(r) = v["choices"][0]["message"]["refusal"].as_str() {
        return Err(format!("it declined: {r}"));
    }
    v["choices"][0]["message"]["content"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| "the answer was empty".into())
}

/// Anthropic's Messages API.
pub fn claude_body(a: &AiSettings, png: &[u8], context: &str) -> serde_json::Value {
    serde_json::json!({
        "model": a.model(),
        "max_tokens": 16000,
        "system": SYSTEM,
        "output_config": {
            "effort": "medium",
            "format": {"type": "json_schema", "schema": schema()}
        },
        // (if the model declines, the API tries the one it picks for that instead)
        "fallbacks": "default",
        "messages": [{"role": "user", "content": [
            {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": b64(png)}},
            {"type": "text", "text": prompt(context)}
        ]}]
    })
}

fn ask_claude(a: &AiSettings, png: &[u8], context: &str) -> Result<String, String> {
    let v = send(
        agent()
            .post("https://api.anthropic.com/v1/messages")
            .header("x-api-key", a.key())
            .header("anthropic-version", "2026-10-21")
            .header("anthropic-beta", "server-side-fallback-2026-07-01"),
        &claude_body(a, png, context),
    )?;
    if v["stop_reason"].as_str() == Some("refusal") {
        let why = v["stop_details"]["explanation"].as_str().unwrap_or("");
        return Err(format!("it declined to critique this picture. {why}")
            .trim()
            .to_string());
    }
    let text: String = v["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b["type"] == "text")
        .filter_map(|b| b["text"].as_str())
        .collect();
    if text.is_empty() {
        return Err("the answer was empty".into());
    }
    Ok(text)
}

/// Where the Codex app is (on the PATH, or where its installer puts it).
pub fn codex_path() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "codex.exe" } else { "codex" };
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if let Some(h) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let h = PathBuf::from(h);
        dirs.push(h.join(".local/bin"));
        dirs.push(h.join(".npm-global/bin"));
        dirs.push(h.join(".cargo/bin"));
    }
    dirs.into_iter().map(|d| d.join(exe)).find(|p| p.is_file())
}

/// Whether the Codex app is there and signed in with ChatGPT: (found, what it says).
pub fn codex_status() -> (bool, String) {
    let Some(exe) = codex_path() else {
        return (
            false,
            "The Codex app isn't installed. Install it from OpenAI (developers.openai.com/codex), \
             then sign in with your ChatGPT account: codex login."
                .into(),
        );
    };
    let out = std::process::Command::new(exe)
        .args(["login", "status"])
        .stdin(std::process::Stdio::null())
        .output();
    match out {
        Ok(o) => {
            let said = format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            );
            let line = said
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("")
                .trim();
            if o.status.success() && line.to_lowercase().contains("logged in") {
                (true, format!("Codex app found: {line}."))
            } else {
                (
                    false,
                    "The Codex app is installed but not signed in. Run codex login and sign in \
                     with your ChatGPT account."
                        .into(),
                )
            }
        }
        Err(e) => (false, format!("The Codex app couldn't be started ({e}).")),
    }
}

/// The Codex app's command for a critique: read-only, in `dir` (holding only the picture),
/// the answer written to `out` in the schema's shape.
pub fn codex_args(
    a: &AiSettings,
    dir: &Path,
    png: &Path,
    schema: &Path,
    out: &Path,
) -> Vec<String> {
    let mut v: Vec<String> = [
        "exec",
        "--skip-git-repo-check",
        "--ephemeral",
        "--sandbox",
        "read-only",
        "--color",
        "never",
    ]
    .map(String::from)
    .to_vec();
    v.extend([
        "-C".into(),
        dir.to_string_lossy().into_owned(),
        "-i".into(),
        png.to_string_lossy().into_owned(),
        "--output-schema".into(),
        schema.to_string_lossy().into_owned(),
        "-o".into(),
        out.to_string_lossy().into_owned(),
    ]);
    let m = a.model();
    if !m.is_empty() {
        v.extend(["-m".into(), m]);
    }
    // (the prompt comes on standard input)
    v.push("-".into());
    v
}

/// A new temporary folder only this user can open (a name nobody could have made first).
fn private_dir() -> Result<PathBuf, String> {
    let base = std::env::temp_dir();
    for k in 0..16u32 {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let tag = blake3::hash(format!("{}-{n}-{k}", std::process::id()).as_bytes()).to_hex();
        let dir = base.join(format!("krayumi-check-{}", &tag[..20]));
        let mut b = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        // (`create`, not `create_all`: it fails if the name's taken, and then another is tried)
        if b.create(&dir).is_ok() {
            return Ok(dir);
        }
    }
    Err("no temporary folder could be made".into())
}

fn ask_codex(a: &AiSettings, png: &[u8], context: &str) -> Result<String, String> {
    let exe = codex_path().ok_or("the Codex app isn't installed (Settings › Drawing checks)")?;
    let dir = private_dir()?;
    let result = (|| {
        let (pic, sch, out) = (
            dir.join("drawing.png"),
            dir.join("schema.json"),
            dir.join("answer.json"),
        );
        std::fs::write(&pic, png).map_err(|e| e.to_string())?;
        std::fs::write(&sch, SCHEMA).map_err(|e| e.to_string())?;
        // (what it says while working goes to a file: a pipe nobody reads could fill and
        // stop it)
        let log = std::fs::File::create(dir.join("codex.log")).map_err(|e| e.to_string())?;
        let mut child = std::process::Command::new(exe)
            .args(codex_args(a, &dir, &pic, &sch, &out))
            .current_dir(&dir)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(log)
            .spawn()
            .map_err(|e| format!("the Codex app couldn't be started ({e})"))?;
        if let Some(mut i) = child.stdin.take() {
            use std::io::Write;
            let _ = i.write_all(format!("{SYSTEM}\n\n{}", prompt(context)).as_bytes());
        }
        // (waited for, at most TIMEOUT)
        let started = std::time::Instant::now();
        let status = loop {
            if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
                break s;
            }
            if started.elapsed() > TIMEOUT {
                let _ = child.kill();
                let _ = child.wait();
                return Err("the Codex app took too long".to_string());
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        if !status.success() {
            let err = std::fs::read_to_string(dir.join("codex.log")).unwrap_or_default();
            let last = err
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("");
            return Err(format!("the Codex app stopped: {}", last.trim()));
        }
        std::fs::read_to_string(&out).map_err(|_| "the Codex app gave no answer".to_string())
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_read_even_wrapped_and_out_of_range_places_dropped() {
        let t = "Here you go:\n```json\n{\"summary\":\"Lively.\",\"praise\":[\"Good gesture\"],\
                 \"fixes\":[{\"title\":\"Hands\",\"tip\":\"Block them in\",\"x\":0.4,\"y\":0.6,\"r\":0.1},\
                 {\"title\":\"Values\",\"tip\":\"Group them\",\"x\":-1,\"y\":-1,\"r\":-1}]}\n```";
        let r = parse(t).unwrap();
        assert_eq!(r.summary, "Lively.");
        assert_eq!(r.fixes.len(), 2);
        assert_eq!(r.fixes[0].x, 0.4);
        assert_eq!(r.fixes[1].r, -1.0);
        assert!(parse("no json").is_err());
    }

    #[test]
    fn requests_have_the_picture_the_schema_and_the_model() {
        let png = png_of(4, 2, &[255u8; 32]).unwrap();
        let a = AiSettings {
            provider: Provider::Claude,
            claude_key: "k".into(),
            ..AiSettings::default()
        };
        let c = claude_body(&a, &png, "a cat");
        assert_eq!(c["model"], "claude-opus-5-5");
        assert_eq!(c["output_config"]["format"]["type"], "json_schema");
        assert_eq!(
            c["messages"][0]["content"][0]["source"]["media_type"],
            "image/png"
        );
        assert!(
            c["messages"][0]["content"][1]["text"]
                .as_str()
                .unwrap()
                .contains("a cat")
        );
        let o = openai_body(
            &AiSettings {
                provider: Provider::OpenAi,
                model: "my-model".into(),
                ..AiSettings::default()
            },
            &png,
            "",
        );
        assert_eq!(o["model"], "my-model");
        assert!(
            o["messages"][1]["content"][1]["image_url"]["url"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,")
        );
        assert_eq!(o["response_format"]["json_schema"]["strict"], true);
        let args = codex_args(
            &AiSettings::default(),
            Path::new("/t"),
            Path::new("/t/d.png"),
            Path::new("/t/s.json"),
            Path::new("/t/o.json"),
        );
        assert!(
            args.windows(2)
                .any(|w| w[0] == "--sandbox" && w[1] == "read-only")
        );
        assert!(args.windows(2).any(|w| w[0] == "-i" && w[1] == "/t/d.png"));
        assert!(
            !args.contains(&"-m".to_string()),
            "Codex's own model by default"
        );
    }

    #[test]
    fn keys_are_masked_and_settings_need_a_key_for_apis() {
        assert_eq!(masked("sk-abcdef1234"), "•••• 1234");
        assert_eq!(masked(""), "");
        assert!(AiSettings::default().ready(), "Codex needs no key");
        let mut a = AiSettings {
            provider: Provider::OpenAi,
            ..AiSettings::default()
        };
        assert!(!a.ready());
        a.set_key("x");
        assert!(a.ready());
        // (each service its own key: switching never sends one to another)
        a.provider = Provider::Claude;
        assert_eq!(a.key(), "");
        assert!(!a.ready());
        // (a key only goes over https, or to this computer)
        a.provider = Provider::OpenAi;
        a.base_url = "http://example.com/v1".into();
        assert!(!a.ready());
        a.base_url = "http://localhost:11434/v1".into();
        assert!(a.ready());
        assert!(!format!("{a:?}").contains("\"x\""), "keys aren't printed");
    }

    #[test]
    fn the_temporary_folder_is_private() {
        let d = private_dir().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&d).unwrap().permissions().mode() & 0o077,
                0
            );
        }
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_big_picture_is_shrunk() {
        let png = png_of(4000, 1000, &vec![0u8; 4000 * 1000 * 4]).unwrap();
        let img = image::load_from_memory(&png).unwrap();
        assert_eq!(img.width(), SIDE);
    }

    #[test]
    fn settings_are_kept_privately() {
        let a = AiSettings {
            provider: Provider::Claude,
            claude_key: "secret".into(),
            ..AiSettings::default()
        };
        save(&a).unwrap();
        assert_eq!(load(), a);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(file()).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "only the person can read it");
        }
    }

    /// A real critique from the Codex app on this computer (signed in with ChatGPT):
    /// `cargo test -p krayumi-native live_codex -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_codex_critique() {
        let (w, h) = (400u32, 300u32);
        let mut px = vec![255u8; (w * h * 4) as usize];
        // two circles that just touch: a tangent
        for (cx, cy) in [(140.0f32, 150.0f32), (262.0, 150.0)] {
            for k in 0..2000 {
                let a = k as f32 / 2000.0 * std::f32::consts::TAU;
                for d in -2..=2 {
                    let r = 60.0 + d as f32 * 0.5;
                    let (x, y) = ((cx + r * a.cos()) as u32, (cy + r * a.sin()) as u32);
                    let i = ((y * w + x) * 4) as usize;
                    px[i..i + 3].copy_from_slice(&[20, 20, 25]);
                }
            }
        }
        let png = png_of(w, h, &px).unwrap();
        let t = std::time::Instant::now();
        let r = critique(&AiSettings::default(), &png, "400 × 300 px, two circles");
        eprintln!("{:?} in {:?}", r, t.elapsed());
        let r = r.unwrap();
        assert!(!r.summary.is_empty());
    }
}
