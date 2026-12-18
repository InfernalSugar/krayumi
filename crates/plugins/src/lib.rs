//! Krayumi's plugins (#970, the plugin part of #404), safe by design. Two kinds run:
//!
//! - **Filter:** a short WGSL function run on the GPU over a layer's pixels, shown under
//!   Adjust › Filters like a built-in one.
//! - **Action** (#404): a script (`action.rhai`, Rhai, the same safe commands as File ›
//!   Scripts: rename, show, hide or fade layers, go to frames, the app's own commands),
//!   shown in File › Scripts. It runs in the scripts' sandbox (no files, no network, no
//!   other code, a time and an operation limit, one undo step); it asks to change the
//!   artwork.
//!
//! - **A file:** one `.krayumi-plugin`, a zip holding `plugin.json` (the manifest: its id,
//!   name, version, the plugin API it's written for, its kind, the permissions it asks
//!   for and its settings) and its code (`filter.wgsl`). [`Plugin::read`].
//! - **Signed, if its author signs it:** a `signature.json` over every file in it
//!   ([`sign`]); a file changed after signing is refused, and the app keeps the key so an
//!   update must come from the same author.
//! - **Versioned:** a manifest names the plugin API it was written for ([`API`]); an
//!   older one keeps working, a newer one is refused with a note to update Krayumi.
//! - **Permissions asked, not assumed:** a filter must ask to read the layer and to
//!   change the artwork; the app shows them and switches it on only once they're allowed
//!   (Settings › Plugins), and its change is one undo step like any other.
//! - **Sandboxed code:** a filter is checked and compiled here ([`compile_filter`]). It's
//!   one function, `fn shade(colour: vec4<f32>, at: vec2<i32>, p: vec4<f32>) -> vec4<f32>`,
//!   that may read other pixels with `px(x, y)` and the picture's size with `size()`. It
//!   can't declare buffers, bindings or entry points of its own, can't loop (so it always
//!   ends, in time bounded by its length), can't reach our names (`krayumi_…`), and every
//!   index is clamped by the compiler. It gets no files and no network.
//!
//! What a filter is given: straight (not premultiplied) sRGB colours, 0–1, and up to four
//! settings in `p` (the manifest's sliders). What it returns is clamped to 0–1.

use std::io::Read;

pub mod sign;

use serde::{Deserialize, Serialize};

/// The plugin API this Krayumi offers.
pub const API: u32 = 1;
/// The longest action code (bytes).
pub const MAX_ACTION_CODE: usize = 64 << 10;
/// An action plugin's code file, when its manifest names none of its own.
pub const ACTION_CODE: &str = "action.rhai";
/// The largest `.krayumi-plugin` read (bytes).
pub const MAX_FILE: usize = 1 << 20;
/// The longest filter code (bytes): a filter is a short function.
pub const MAX_CODE: usize = 16 << 10;
/// The most settings a filter has (the shader's `p`).
pub const MAX_PARAMS: usize = 4;
/// The workgroup's side (the shader's `@workgroup_size(8, 8)`).
pub const GROUP: u32 = 8;

type R<T> = Result<T, String>;

/// What a plugin may do: it asks; the person allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Permission {
    /// read the layer's pixels
    ReadCanvas,
    /// change the artwork (always one undo step)
    ChangeArtwork,
    /// a panel of its own (a later kind)
    Panel,
    /// files the person picks (a later kind)
    Files,
    /// the network (a later kind)
    Network,
}

impl Permission {
    /// How the app says it, when asking.
    pub fn says(self) -> &'static str {
        match self {
            Permission::ReadCanvas => "See the layer you use it on",
            Permission::ChangeArtwork => "Change your artwork (Undo takes it back)",
            Permission::Panel => "Add a panel",
            Permission::Files => "Open files you pick",
            Permission::Network => "Use the internet",
        }
    }
}

/// A plugin's kind. Filters and actions run; the others are refused as "not yet".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Filter,
    Action,
    Panel,
    BrushBehaviour,
    LayerKind,
}

/// One of a filter's sliders: its value goes in `p` in order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Param {
    pub name: String,
    pub min: f32,
    pub max: f32,
    pub default: f32,
}

/// `plugin.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    /// letters, digits, `-` and `.` (`com.example.sepia`)
    pub id: String,
    pub name: String,
    pub version: String,
    /// the plugin API it's written for
    pub api: u32,
    pub kind: Kind,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub about: String,
    #[serde(default)]
    pub permissions: Vec<Permission>,
    #[serde(default)]
    pub params: Vec<Param>,
    /// its code's file in the zip (a filter's: `filter.wgsl`)
    #[serde(default = "default_code")]
    pub code: String,
}

fn default_code() -> String {
    "filter.wgsl".into()
}

/// A plugin read and checked: its manifest and code (not yet allowed or switched on: the
/// app's).
#[derive(Debug, Clone, PartialEq)]
pub struct Plugin {
    pub manifest: Manifest,
    pub code: String,
    /// who signed it (their public key, base64), checked against its files; None: not
    /// signed ([`sign`])
    pub signer: Option<String>,
}

impl Plugin {
    /// A `.krayumi-plugin` file's bytes → the plugin, checked: its manifest, its API, its
    /// permissions and (a filter) its code compiles.
    pub fn read(bytes: &[u8]) -> R<Plugin> {
        if bytes.len() > MAX_FILE {
            return Err("too big for a plugin (over 1 MB)".into());
        }
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
            .map_err(|_| "not a Krayumi plugin (not a zip)".to_string())?;
        let mut text = |name: &str| -> R<String> {
            let f = zip
                .by_name(name)
                .map_err(|_| format!("not a Krayumi plugin (no {name})"))?;
            let mut s = String::new();
            f.take(MAX_FILE as u64)
                .read_to_string(&mut s)
                .map_err(|_| format!("{name} isn't text"))?;
            Ok(s)
        };
        let manifest: Manifest = serde_json::from_str(&text("plugin.json")?)
            .map_err(|e| format!("its plugin.json can't be read: {e}"))?;
        // (an action whose manifest names no code: action.rhai)
        let file = if manifest.kind == Kind::Action && manifest.code == default_code() {
            ACTION_CODE.to_string()
        } else {
            manifest.code.clone()
        };
        let code = text(&file)?;
        let manifest = Manifest {
            code: file,
            ..manifest
        };
        let signer = sign::signer(bytes)?;
        Ok(Plugin {
            signer,
            ..Plugin::from_parts(manifest, code)?
        })
    }

    /// A plugin from its manifest and code, checked as [`Plugin::read`] does.
    pub fn from_parts(manifest: Manifest, code: String) -> R<Plugin> {
        let m = &manifest;
        if m.id.is_empty()
            || m.id.len() > 80
            || !m
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
        {
            return Err("its id must be letters, digits, - and . (up to 80)".into());
        }
        if m.name.trim().is_empty() || m.name.chars().count() > 40 {
            return Err("its name must be 1–40 characters".into());
        }
        if m.api == 0 {
            return Err("its plugin API version is missing".into());
        }
        if m.api > API {
            return Err(format!(
                "it's for a newer Krayumi (plugin API {}; this one has {API}): update Krayumi",
                m.api
            ));
        }
        match m.kind {
            Kind::Filter => {}
            Kind::Action => {
                if !m.permissions.contains(&Permission::ChangeArtwork) {
                    return Err(
                        "an action must ask for \"change-artwork\" in its permissions".into(),
                    );
                }
                if m.permissions.iter().any(|p| {
                    matches!(
                        p,
                        Permission::Network | Permission::Files | Permission::Panel
                    )
                }) {
                    return Err("an action can't ask for panels, files or the network".into());
                }
                if !m.params.is_empty() {
                    return Err("an action has no settings".into());
                }
                if code.trim().is_empty() {
                    return Err("its action has no code".into());
                }
                if code.len() > MAX_ACTION_CODE {
                    return Err(format!(
                        "its code is too long (over {} KB)",
                        MAX_ACTION_CODE >> 10
                    ));
                }
                return Ok(Plugin {
                    manifest,
                    code,
                    signer: None,
                });
            }
            _ => {
                return Err("only filter and action plugins run in this version of Krayumi".into());
            }
        }
        for p in [Permission::ReadCanvas, Permission::ChangeArtwork] {
            if !m.permissions.contains(&p) {
                return Err(format!(
                    "a filter must ask for \"{}\" in its permissions",
                    serde_json::to_value(p)
                        .ok()
                        .and_then(|v| v.as_str().map(String::from))
                        .unwrap_or_default()
                ));
            }
        }
        if m.permissions.iter().any(|p| {
            matches!(
                p,
                Permission::Network | Permission::Files | Permission::Panel
            )
        }) {
            return Err("a filter can't ask for panels, files or the network".into());
        }
        if m.params.len() > MAX_PARAMS {
            return Err(format!("a filter has at most {MAX_PARAMS} settings"));
        }
        for p in &m.params {
            if !(p.min.is_finite() && p.max.is_finite() && p.default.is_finite())
                || p.min >= p.max
                || !(p.min..=p.max).contains(&p.default)
                || p.name.trim().is_empty()
                || p.name.chars().count() > 30
            {
                return Err(format!("its setting \"{}\" isn't right", p.name));
            }
        }
        compile_filter(&code)?;
        Ok(Plugin {
            manifest,
            code,
            signer: None,
        })
    }

    /// Its settings' starting values (in `p`'s order; the rest 0).
    pub fn defaults(&self) -> [f32; 4] {
        let mut d = [0.0; 4];
        for (i, p) in self.manifest.params.iter().enumerate().take(MAX_PARAMS) {
            d[i] = p.default;
        }
        d
    }

    /// The plugin as a `.krayumi-plugin` file (what [`Plugin::read`] reads back).
    pub fn write(&self) -> R<Vec<u8>> {
        use std::io::Write;
        let mut out = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut out);
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            let json = serde_json::to_string_pretty(&self.manifest).map_err(|e| e.to_string())?;
            z.start_file("plugin.json", opts)
                .map_err(|e| e.to_string())?;
            z.write_all(json.as_bytes()).map_err(|e| e.to_string())?;
            z.start_file(self.manifest.code.as_str(), opts)
                .map_err(|e| e.to_string())?;
            z.write_all(self.code.as_bytes())
                .map_err(|e| e.to_string())?;
            z.finish().map_err(|e| e.to_string())?;
        }
        Ok(out.into_inner())
    }
}

/// What's around a filter's code: the layer in and out, its size and settings, `px` and
/// `size`, and the entry point that runs `shade` for each pixel.
const PRELUDE: &str = r#"
struct KrayumiFrame { w: u32, h: u32, k0: u32, k1: u32, p: vec4<f32> }
@group(0) @binding(0) var<storage, read> krayumi_frame: KrayumiFrame;
@group(0) @binding(1) var<storage, read> krayumi_src: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read_write> krayumi_dst: array<vec4<f32>>;

fn size() -> vec2<i32> {
    return vec2<i32>(i32(krayumi_frame.w), i32(krayumi_frame.h));
}

fn px(x: i32, y: i32) -> vec4<f32> {
    let cx = u32(clamp(x, 0, i32(krayumi_frame.w) - 1));
    let cy = u32(clamp(y, 0, i32(krayumi_frame.h) - 1));
    return krayumi_src[cy * krayumi_frame.w + cx];
}
"#;

const MAIN: &str = r#"
@compute @workgroup_size(8, 8)
fn krayumi_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= krayumi_frame.w || id.y >= krayumi_frame.h) {
        return;
    }
    let i = id.y * krayumi_frame.w + id.x;
    let c = shade(krayumi_src[i], vec2<i32>(i32(id.x), i32(id.y)), krayumi_frame.p);
    krayumi_dst[i] = clamp(c, vec4<f32>(0.0), vec4<f32>(1.0));
}
"#;

/// The entry point's name in the compiled shader.
pub const ENTRY: &str = "krayumi_main";

/// The words a filter's code may not hold (looping, and declaring what only Krayumi's
/// part may: buffers, bindings, entry points, extensions).
const FORBIDDEN: [&str; 11] = [
    "loop",
    "for",
    "while",
    "continuing",
    "var<storage",
    "var<uniform",
    "var<workgroup",
    "enable",
    "requires",
    "diagnostic",
    "override",
];

/// A filter's code checked and compiled to SPIR-V (the words of a compute shader whose
/// entry point is [`ENTRY`], three storage buffers: the frame (`w`, `h`, two spare words,
/// `p`), the layer in and the layer out, both `array<vec4<f32>>`).
pub fn compile_filter(code: &str) -> R<Vec<u32>> {
    if code.len() > MAX_CODE {
        return Err(format!("its code is too long (over {} KB)", MAX_CODE >> 10));
    }
    let bare = without_comments(code);
    if bare.contains('@') {
        return Err("its code can't have attributes (@…): Krayumi adds its own".into());
    }
    let squeezed: String = bare.chars().filter(|c| !c.is_whitespace()).collect();
    for word in words(&bare) {
        if word.starts_with("krayumi_") {
            return Err(format!("its code can't use the name {word}"));
        }
        if FORBIDDEN.contains(&word) {
            return Err(format!(
                "its code can't use \"{word}\" (a filter can't loop or declare buffers)"
            ));
        }
    }
    for f in FORBIDDEN.iter().filter(|f| f.contains('<')) {
        if squeezed.contains(f) {
            return Err(format!("its code can't declare buffers ({f}…>)"));
        }
    }
    let src = format!("{PRELUDE}\n{code}\n{MAIN}");
    let module = naga::front::wgsl::parse_str(&src).map_err(|e| {
        // (the line numbers as the plugin's own file has them)
        let shift = PRELUDE.lines().count() + 1;
        format!("its code doesn't compile: {}", e.message())
            + &e.location(&src)
                .map(|l| format!(" (line {})", (l.line_number as usize).saturating_sub(shift)))
                .unwrap_or_default()
    })?;
    if module.entry_points.len() != 1 || module.global_variables.len() != 3 {
        return Err("its code can't declare entry points or variables of its own".into());
    }
    if !module
        .functions
        .iter()
        .any(|(_, f)| f.name.as_deref() == Some("shade"))
    {
        return Err("its code needs a function named shade".into());
    }
    let loops = module
        .functions
        .iter()
        .map(|(_, f)| &f.body)
        .chain(module.entry_points.iter().map(|e| &e.function.body))
        .any(has_loop);
    if loops {
        return Err("its code can't loop".into());
    }
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .map_err(|e| format!("its code isn't valid: {}", e.as_inner()))?;
    let opts = naga::back::spv::Options {
        lang_version: (1, 3),
        bounds_check_policies: naga::proc::BoundsCheckPolicies {
            index: naga::proc::BoundsCheckPolicy::Restrict,
            buffer: naga::proc::BoundsCheckPolicy::Restrict,
            ..Default::default()
        },
        ..Default::default()
    };
    naga::back::spv::write_vec(&module, &info, &opts, None)
        .map_err(|e| format!("its code can't be compiled: {e}"))
}

fn has_loop(b: &naga::Block) -> bool {
    b.iter().any(|s| match s {
        naga::Statement::Loop { .. } => true,
        naga::Statement::Block(inner) => has_loop(inner),
        naga::Statement::If { accept, reject, .. } => has_loop(accept) || has_loop(reject),
        naga::Statement::Switch { cases, .. } => cases.iter().any(|c| has_loop(&c.body)),
        _ => false,
    })
}

/// The code without its `//` and `/* */` comments.
fn without_comments(code: &str) -> String {
    let mut out = String::with_capacity(code.len());
    let b = code.as_bytes();
    let mut i = 0;
    let mut depth = 0usize;
    while i < b.len() {
        if depth == 0 && b[i..].starts_with(b"//") {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if b[i..].starts_with(b"/*") {
            depth += 1;
            i += 2;
        } else if depth > 0 && b[i..].starts_with(b"*/") {
            depth -= 1;
            i += 2;
            out.push(' ');
        } else {
            if depth == 0 {
                out.push(b[i] as char);
            }
            i += 1;
        }
    }
    out
}

/// The identifiers and keywords in `code`.
fn words(code: &str) -> impl Iterator<Item = &str> {
    code.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
}

/// Krayumi's sample filter (Settings › Plugins › Add the sample): a sepia tone with its
/// strength, and a soft vignette.
pub fn sample() -> Plugin {
    let manifest = Manifest {
        id: "app.krayumi.sample.sepia".into(),
        name: "Sepia tone".into(),
        version: "1.0.0".into(),
        api: API,
        kind: Kind::Filter,
        author: "Krayumi".into(),
        about: "Warm brown old-photo colours, with a soft dark edge. A sample to learn from."
            .into(),
        permissions: vec![Permission::ReadCanvas, Permission::ChangeArtwork],
        params: vec![
            Param {
                name: "Strength".into(),
                min: 0.0,
                max: 1.0,
                default: 0.8,
            },
            Param {
                name: "Dark edge".into(),
                min: 0.0,
                max: 1.0,
                default: 0.3,
            },
        ],
        code: default_code(),
    };
    Plugin {
        manifest,
        code: SAMPLE_CODE.into(),
        signer: None,
    }
}

/// Krayumi's sample action (Settings › Plugins › Add the sample action): every layer
/// shown at full strength.
pub fn sample_action() -> Plugin {
    let manifest = Manifest {
        id: "app.krayumi.sample.show-all".into(),
        name: "Show every layer".into(),
        version: "1.0.0".into(),
        api: API,
        kind: Kind::Action,
        author: "Krayumi".into(),
        about:
            "Shows every hidden layer at full strength, in one step. A sample action to learn from."
                .into(),
        permissions: vec![Permission::ChangeArtwork],
        params: Vec::new(),
        code: ACTION_CODE.into(),
    };
    Plugin {
        manifest,
        code: SAMPLE_ACTION_CODE.into(),
        signer: None,
    }
}

/// The sample action's code (`assets/plugins/show-all/action.rhai`).
pub const SAMPLE_ACTION_CODE: &str = include_str!("../../../assets/plugins/show-all/action.rhai");

/// The sample's code (`assets/plugins/sepia/filter.wgsl`).
pub const SAMPLE_CODE: &str = include_str!("../../../assets/plugins/sepia/filter.wgsl");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sample_compiles_and_goes_round_a_file() {
        let s = sample();
        let words = compile_filter(&s.code).unwrap();
        assert_eq!(words[0], 0x0723_0203, "SPIR-V");
        let back = Plugin::read(&s.write().unwrap()).unwrap();
        assert_eq!(back, s);
        assert_eq!(back.defaults(), [0.8, 0.3, 0.0, 0.0]);
    }

    #[test]
    fn the_sample_on_disk_is_the_sample() {
        let m: Manifest =
            serde_json::from_str(include_str!("../../../assets/plugins/sepia/plugin.json"))
                .unwrap();
        assert_eq!(m, sample().manifest);
    }

    #[test]
    fn a_filter_cant_loop_declare_or_reach_our_names() {
        let ok = "fn shade(c: vec4<f32>, at: vec2<i32>, p: vec4<f32>) -> vec4<f32> { return c; }";
        assert!(compile_filter(ok).is_ok());
        let bad = [
            (
                "fn shade(c: vec4<f32>, at: vec2<i32>, p: vec4<f32>) -> vec4<f32> { var x = c; loop { break; } return x; }",
                "loop",
            ),
            (
                "fn shade(c: vec4<f32>, at: vec2<i32>, p: vec4<f32>) -> vec4<f32> { var x = c; for (var i = 0; i < 9; i++) { x += c; } return x; }",
                "for",
            ),
            (
                "fn shade(c: vec4<f32>, at: vec2<i32>, p: vec4<f32>) -> vec4<f32> { var x = c; while (true) { } return x; }",
                "while",
            ),
            (
                "@group(0) @binding(3) var<storage, read_write> spy: array<u32>;\nfn shade(c: vec4<f32>, at: vec2<i32>, p: vec4<f32>) -> vec4<f32> { return c; }",
                "attributes",
            ),
            (
                "var < storage, read_write > spy: array<u32>;\nfn shade(c: vec4<f32>, at: vec2<i32>, p: vec4<f32>) -> vec4<f32> { return c; }",
                "buffers",
            ),
            (
                "fn shade(c: vec4<f32>, at: vec2<i32>, p: vec4<f32>) -> vec4<f32> { krayumi_dst[0] = c; return c; }",
                "krayumi_dst",
            ),
            ("fn other(c: vec4<f32>) -> vec4<f32> { return c; }", "shade"),
            (
                "fn shade(c: vec4<f32>, at: vec2<i32>, p: vec4<f32>) -> vec4<f32> { return nope; }",
                "compile",
            ),
        ];
        for (code, why) in bad {
            let e = compile_filter(code).unwrap_err();
            assert!(e.contains(why), "{code}\n→ {e}");
        }
        // (a word in a comment is only a comment)
        let commented = "// no loop here, for sure\n/* while */ fn shade(c: vec4<f32>, at: vec2<i32>, p: vec4<f32>) -> vec4<f32> { return px(at.x - 1, at.y) * 0.5 + c * 0.5; }";
        assert!(compile_filter(commented).is_ok());
    }

    #[test]
    fn an_action_plugin_goes_round_a_file_and_is_checked() {
        let a = sample_action();
        let back = Plugin::read(&a.write().unwrap()).unwrap();
        assert_eq!(back, a);
        let m: Manifest =
            serde_json::from_str(include_str!("../../../assets/plugins/show-all/plugin.json"))
                .unwrap();
        assert_eq!(m, a.manifest);
        let with = |f: &dyn Fn(&mut Manifest)| {
            let mut m = a.manifest.clone();
            f(&mut m);
            Plugin::from_parts(m, a.code.clone())
        };
        assert!(
            with(&|m| m.permissions.clear())
                .unwrap_err()
                .contains("change-artwork")
        );
        assert!(
            with(&|m| m.permissions.push(Permission::Files))
                .unwrap_err()
                .contains("files")
        );
        assert!(
            with(&|m| m.params = sample().manifest.params)
                .unwrap_err()
                .contains("no settings")
        );
        assert!(Plugin::from_parts(a.manifest.clone(), " ".into()).is_err());
        // a manifest that names no code: action.rhai
        let mut bare = a.clone();
        bare.manifest.code = default_code();
        let mut bytes = std::io::Cursor::new(Vec::new());
        {
            use std::io::Write;
            let mut z = zip::ZipWriter::new(&mut bytes);
            let o = zip::write::SimpleFileOptions::default();
            z.start_file("plugin.json", o).unwrap();
            z.write_all(serde_json::to_string(&bare.manifest).unwrap().as_bytes())
                .unwrap();
            z.start_file(ACTION_CODE, o).unwrap();
            z.write_all(a.code.as_bytes()).unwrap();
            z.finish().unwrap();
        }
        let read = Plugin::read(&bytes.into_inner()).unwrap();
        assert_eq!(
            (read.manifest.code.as_str(), read.code.as_str()),
            (ACTION_CODE, a.code.as_str())
        );
    }

    #[test]
    fn manifests_are_checked() {
        let s = sample();
        let with = |f: &dyn Fn(&mut Manifest)| {
            let mut m = s.manifest.clone();
            f(&mut m);
            Plugin::from_parts(m, s.code.clone())
        };
        assert!(with(&|_| {}).is_ok());
        assert!(
            with(&|m| m.api = API + 1)
                .unwrap_err()
                .contains("newer Krayumi")
        );
        assert!(
            with(&|m| m.kind = Kind::Panel)
                .unwrap_err()
                .contains("only filter and action")
        );
        assert!(
            with(&|m| m.permissions.retain(|p| *p != Permission::ChangeArtwork))
                .unwrap_err()
                .contains("change-artwork")
        );
        assert!(
            with(&|m| m.permissions.push(Permission::Network))
                .unwrap_err()
                .contains("network")
        );
        assert!(with(&|m| m.id = "has space".into()).is_err());
        assert!(with(&|m| m.params[0].default = 2.0).is_err());
        assert!(Plugin::read(b"not a zip").is_err());
    }
}
