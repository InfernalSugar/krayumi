//! Game and web export (S15-T10): the open scene's animation straight into a game engine
//! or a web page, set up, with no manual import work.
//!
//! - **Sprites:** every frame of every cut of the open scene (each cut an animation named
//!   after it), drawn as exports draw them (visible layers, motion keys), trimmed to its
//!   paint, the same picture kept once, packed into one texture atlas (padded, power-of-two
//!   sized). Pixel art stays sharp (whole-number scales, point filtering where the engine
//!   has a setting for it).
//! - **TexturePacker / Phaser:** the atlas PNG and its JSON (the "hash" layout with
//!   trimming, and each animation's frames), which Phaser loads with `load.atlas` and
//!   most engines' importers read.
//! - **Godot 4:** the atlas and a `SpriteFrames` resource (`.tres`): each frame an
//!   `AtlasTexture` with its trim margin, each animation at the cut's rate, looping. Drop
//!   both in the project and give the resource to an `AnimatedSprite2D`.
//! - **Unity:** the atlas with its `.meta` (sprite mode Multiple, every sprite's rect and
//!   pivot, so trimmed frames stay aligned; point filtering for pixel art) and an
//!   `AnimationClip` (`.anim`, with its `.meta`) for each animation. Drop the folder into
//!   Assets and drag a clip onto a sprite.
//! - **Lottie** (for web pages and apps): vector layers' strokes become vector paths shown on
//!   their frames, motion keys become the layers' transforms; anything else (paint, fills,
//!   pictures) can't be a vector and goes in as a picture, and the export says which
//!   layers those were.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::Engine;
use super::frames;
use crate::state::State;

pub const OPEN: &str = "Game export…";
/// the export: this, then the target's index in [`TARGETS`]
pub const DO: &str = "Game export: ";
pub const CLOSE: &str = "Game export: close";

/// What it can make: (name, what it writes).
pub const TARGETS: [(&str, &str); 5] = [
    ("TexturePacker / Phaser", "an atlas PNG and its JSON"),
    ("Godot 4", "an atlas PNG and a SpriteFrames .tres"),
    (
        "Unity",
        "an atlas PNG with its .meta and an AnimationClip for each cut",
    ),
    (
        "Lottie",
        "a .json for web pages and apps (vector layers as vectors)",
    ),
    (
        "Rive",
        "a .riv for the Rive runtimes (vector layers as vectors)",
    ),
];

/// The window (in [`State::game_export`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GameUi {
    pub open: bool,
    pub target: usize,
    /// 1–4 times the canvas's size (pixel art: whole pixels stay sharp)
    pub scale: u32,
    /// what the last export wrote, or why it couldn't
    pub note: String,
}

/// A frame's picture, trimmed: its pixels, size, and where it sits on the uncut frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Sprite {
    pub rgba: Vec<u8>,
    pub w: u32,
    pub h: u32,
    pub ox: u32,
    pub oy: u32,
}

/// An animation: its name, frames a second, each frame's sprite.
#[derive(Debug, Clone, PartialEq)]
pub struct Anim {
    pub name: String,
    pub fps: u32,
    pub frames: Vec<usize>,
}

/// Everything rendered: the uncut frame's size, the sprites (each once), the animations.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub fw: u32,
    pub fh: u32,
    pub sprites: Vec<Sprite>,
    pub anims: Vec<Anim>,
}

/// A frame trimmed to its paint (none: nothing painted; a 1×1 clear sprite stands in).
pub fn trim(rgba: &[u8], w: u32, h: u32) -> Sprite {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if rgba[((y * w + x) * 4 + 3) as usize] > 0 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    if x0 == u32::MAX {
        return Sprite {
            rgba: vec![0; 4],
            w: 1,
            h: 1,
            ox: 0,
            oy: 0,
        };
    }
    let (tw, th) = (x1 - x0 + 1, y1 - y0 + 1);
    let mut out = Vec::with_capacity((tw * th * 4) as usize);
    for y in y0..=y1 {
        let a = ((y * w + x0) * 4) as usize;
        out.extend_from_slice(&rgba[a..a + (tw * 4) as usize]);
    }
    Sprite {
        rgba: out,
        w: tw,
        h: th,
        ox: x0,
        oy: y0,
    }
}

/// Sprites packed in rows (tallest first), `pad` pixels apart: the atlas's size (powers
/// of two) and each sprite's place.
pub fn pack(sprites: &[Sprite], pad: u32) -> (u32, u32, Vec<(u32, u32)>) {
    let area: u64 = sprites
        .iter()
        .map(|s| ((s.w + pad) as u64) * ((s.h + pad) as u64))
        .sum();
    let widest = sprites.iter().map(|s| s.w + pad * 2).max().unwrap_or(1);
    let mut width = ((area as f64).sqrt() * 1.1).ceil().max(widest as f64) as u32;
    width = width.next_power_of_two();
    let mut order: Vec<usize> = (0..sprites.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(sprites[i].h));
    let mut at = vec![(0, 0); sprites.len()];
    let (mut x, mut y, mut row) = (pad, pad, 0);
    for i in order {
        let s = &sprites[i];
        if x + s.w + pad > width {
            x = pad;
            y += row + pad;
            row = 0;
        }
        at[i] = (x, y);
        x += s.w + pad;
        row = row.max(s.h);
    }
    let height = (y + row + pad).next_power_of_two();
    (width, height, at)
}

/// The atlas picture.
pub fn atlas(sprites: &[Sprite], w: u32, h: u32, at: &[(u32, u32)]) -> Vec<u8> {
    let mut out = vec![0u8; (w * h * 4) as usize];
    for (s, &(x, y)) in sprites.iter().zip(at) {
        for r in 0..s.h {
            let src = (r * s.w * 4) as usize;
            let dst = (((y + r) * w + x) * 4) as usize;
            out[dst..dst + (s.w * 4) as usize]
                .copy_from_slice(&s.rgba[src..src + (s.w * 4) as usize]);
        }
    }
    out
}

/// Every frame of every cut of the open scene, rendered `k` times the size, trimmed, the
/// same picture once.
pub fn render(e: &mut Engine, s: &State, k: u32) -> Result<Sheet, String> {
    frames::catch_up(e, s);
    let (w, h) = (e.painter.width(), e.painter.height());
    let k = k.clamp(1, 4);
    let (fw, fh) = (w * k, h * k);
    let hidden = super::export::hidden_for(s, 0, None);
    let si = s.cuts.scene;
    let sc = s.cuts.scenes.get(si).ok_or("no scene")?;
    let mut sprites: Vec<Sprite> = Vec::new();
    let mut seen: HashMap<blake3::Hash, usize> = HashMap::new();
    let mut anims = Vec::new();
    let mut names: HashMap<String, usize> = HashMap::new();
    for (ci, cut) in sc.cuts.iter().enumerate() {
        let len = frames::cuts::len_of(s, si, ci).max(1);
        let mut list = Vec::new();
        for f in 0..len {
            let pairs = frames::cuts::pairs_at(s, (si, ci, f));
            let ds: Vec<u32> = pairs.chunks(2).filter_map(|c| c.get(1).copied()).collect();
            frames::load_drawings(e, &ds);
            let moved = super::motion::motions_at(s, f);
            let mut px = e
                .painter
                .render_frame_alpha_moved(&pairs, 1, &hidden, &moved);
            if px.len() != (w * h * 4) as usize {
                return Err("a frame couldn't be made".into());
            }
            if k > 1 {
                px = super::export::resize::grow(&px, w, h, k);
            }
            let sp = trim(&px, fw, fh);
            let key = blake3::hash(
                &[
                    &sp.rgba[..],
                    &sp.w.to_le_bytes(),
                    &sp.ox.to_le_bytes(),
                    &sp.oy.to_le_bytes(),
                ]
                .concat(),
            );
            let i = *seen.entry(key).or_insert_with(|| {
                sprites.push(sp);
                sprites.len() - 1
            });
            list.push(i);
        }
        // (names kept apart: a second "Cut" is "Cut 2")
        let base = safe_name(&cut.name);
        let n = names.entry(base.clone()).or_insert(0);
        *n += 1;
        let name = if *n == 1 { base } else { format!("{base} {n}") };
        anims.push(Anim {
            name,
            fps: s.fps.max(1),
            frames: list,
        });
    }
    if sprites.len() > 8192 {
        return Err("too many different frames for one atlas".into());
    }
    Ok(Sheet {
        fw,
        fh,
        sprites,
        anims,
    })
}

/// A name a game engine takes (letters, digits, spaces, dashes, underscores).
fn safe_name(n: &str) -> String {
    let s: String = n
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    let s = s.trim().to_string();
    if s.is_empty() { "animation".into() } else { s }
}

fn frame_name(i: usize) -> String {
    format!("frame_{i:04}")
}

/// The TexturePacker / Phaser JSON.
pub fn texturepacker(sheet: &Sheet, image: &str, aw: u32, ah: u32, at: &[(u32, u32)]) -> Value {
    let mut frames = serde_json::Map::new();
    for (i, (sp, &(x, y))) in sheet.sprites.iter().zip(at).enumerate() {
        frames.insert(
            frame_name(i),
            json!({
                "frame": {"x": x, "y": y, "w": sp.w, "h": sp.h},
                "rotated": false,
                "trimmed": sp.w != sheet.fw || sp.h != sheet.fh,
                "spriteSourceSize": {"x": sp.ox, "y": sp.oy, "w": sp.w, "h": sp.h},
                "sourceSize": {"w": sheet.fw, "h": sheet.fh},
                "pivot": {"x": 0.5, "y": 0.5},
            }),
        );
    }
    let anims: serde_json::Map<String, Value> = sheet
        .anims
        .iter()
        .map(|a| {
            (
                a.name.clone(),
                json!(a.frames.iter().map(|i| frame_name(*i)).collect::<Vec<_>>()),
            )
        })
        .collect();
    let tags: Vec<Value> = {
        let mut from = 0usize;
        sheet
            .anims
            .iter()
            .map(|a| {
                let t = json!({"name": a.name, "from": from, "to": from + a.frames.len() - 1, "direction": "forward", "fps": a.fps});
                from += a.frames.len();
                t
            })
            .collect()
    };
    json!({
        "frames": frames,
        "animations": anims,
        "meta": {
            "app": "Krayumi",
            "image": image,
            "format": "RGBA8888",
            "size": {"w": aw, "h": ah},
            "scale": "1",
            "frameTags": tags,
        },
    })
}

/// The Godot 4 SpriteFrames resource.
pub fn godot(sheet: &Sheet, image: &str, at: &[(u32, u32)]) -> String {
    let n = sheet.sprites.len();
    let mut out = format!(
        "[gd_resource type=\"SpriteFrames\" load_steps={} format=3]\n\n",
        n + 2
    );
    out += &format!("[ext_resource type=\"Texture2D\" path=\"{image}\" id=\"1\"]\n\n");
    for (i, (sp, &(x, y))) in sheet.sprites.iter().zip(at).enumerate() {
        out += &format!(
            "[sub_resource type=\"AtlasTexture\" id=\"AtlasTexture_{i}\"]\natlas = ExtResource(\"1\")\nregion = Rect2({x}, {y}, {}, {})\nmargin = Rect2({}, {}, {}, {})\n\n",
            sp.w,
            sp.h,
            sp.ox,
            sp.oy,
            sheet.fw - sp.w,
            sheet.fh - sp.h
        );
    }
    let anims: Vec<String> = sheet
        .anims
        .iter()
        .map(|a| {
            let frames: Vec<String> = a
                .frames
                .iter()
                .map(|i| {
                    format!(
                        "{{\n\"duration\": 1.0,\n\"texture\": SubResource(\"AtlasTexture_{i}\")\n}}"
                    )
                })
                .collect();
            format!(
                "{{\n\"frames\": [{}],\n\"loop\": true,\n\"name\": &\"{}\",\n\"speed\": {:.1}\n}}",
                frames.join(", "),
                a.name.replace('"', "'"),
                a.fps as f32
            )
        })
        .collect();
    out += &format!("[resource]\nanimations = [{}]\n", anims.join(", "));
    out
}

/// A stable Unity guid (32 hex digits) from a name.
fn guid(of: &str) -> String {
    blake3::hash(of.as_bytes()).to_hex()[..32].to_string()
}

/// Unity: the atlas's `.meta` (sprites, pivots), and for each animation its `.anim` and
/// `.meta`: (file name, contents).
pub fn unity(
    sheet: &Sheet,
    image: &str,
    ah: u32,
    at: &[(u32, u32)],
    pixel: bool,
) -> Vec<(String, String)> {
    let tex = guid(&format!("krayumi-atlas:{image}"));
    let id = |i: usize| 21300000 + i as i64 * 2;
    let mut sprites = String::new();
    let mut table = String::new();
    for (i, (sp, &(x, y))) in sheet.sprites.iter().zip(at).enumerate() {
        // Unity's rects go up from the bottom; the pivot is where the uncut frame's middle
        // is, in the trimmed rect (0–1), so frames stay where they were
        let uy = ah - y - sp.h;
        let px = (sheet.fw as f32 / 2.0 - sp.ox as f32) / sp.w as f32;
        let py = (sp.h as f32 - (sheet.fh as f32 / 2.0 - sp.oy as f32)) / sp.h as f32;
        sprites += &format!(
            "    - serializedVersion: 2\n      name: {}\n      rect:\n        serializedVersion: 2\n        x: {x}\n        y: {uy}\n        width: {}\n        height: {}\n      alignment: 9\n      pivot: {{x: {px:.5}, y: {py:.5}}}\n      border: {{x: 0, y: 0, z: 0, w: 0}}\n      outline: []\n      physicsShape: []\n      tessellationDetail: 0\n      bones: []\n      spriteID: {}\n      internalID: {}\n      vertices: []\n      indices: \n      edges: []\n      weights: []\n",
            frame_name(i),
            sp.w,
            sp.h,
            guid(&format!("krayumi-sprite:{image}:{i}")),
            id(i)
        );
        table += &format!("      {}: {}\n", frame_name(i), id(i));
    }
    let filter = if pixel { 0 } else { 1 };
    let meta = format!(
        "fileFormatVersion: 2\nguid: {tex}\nTextureImporter:\n  internalIDToNameTable: []\n  externalObjects: {{}}\n  serializedVersion: 12\n  mipmaps:\n    enableMipMap: 0\n  textureSettings:\n    serializedVersion: 2\n    filterMode: {filter}\n    aniso: 1\n    mipBias: 0\n    wrapU: 1\n    wrapV: 1\n    wrapW: 1\n  maxTextureSize: 8192\n  textureFormat: 1\n  textureCompression: 0\n  alphaUsage: 1\n  alphaIsTransparency: 1\n  spriteMode: 2\n  spriteExtrude: 1\n  spriteMeshType: 0\n  alignment: 0\n  spritePivot: {{x: 0.5, y: 0.5}}\n  spritePixelsToUnits: 100\n  textureType: 8\n  textureShape: 1\n  spriteSheet:\n    serializedVersion: 2\n    sprites:\n{sprites}    outline: []\n    physicsShape: []\n    bones: []\n    spriteID: \n    internalID: 0\n    vertices: []\n    indices: \n    edges: []\n    weights: []\n    secondaryTextures: []\n    nameFileIdTable:\n{table}  userData: \n  assetBundleName: \n  assetBundleVariant: \n"
    );
    let mut out = vec![(format!("{image}.meta"), meta)];
    for a in &sheet.anims {
        let step = 1.0 / a.fps.max(1) as f32;
        let keys: String = a
            .frames
            .iter()
            .enumerate()
            .map(|(k, i)| {
                format!(
                    "      - time: {:.6}\n        value: {{fileID: {}, guid: {tex}, type: 3}}\n",
                    k as f32 * step,
                    id(*i)
                )
            })
            .collect();
        let refs: String = a
            .frames
            .iter()
            .map(|i| format!("    - {{fileID: {}, guid: {tex}, type: 3}}\n", id(*i)))
            .collect();
        let stop = a.frames.len() as f32 * step;
        let clip = format!(
            "%YAML 1.1\n%TAG !u! tag:unity3d.com,2011:\n--- !u!74 &7400000\nAnimationClip:\n  m_ObjectHideFlags: 0\n  m_CorrespondingSourceObject: {{fileID: 0}}\n  m_PrefabInstance: {{fileID: 0}}\n  m_PrefabAsset: {{fileID: 0}}\n  m_Name: {name}\n  serializedVersion: 7\n  m_Legacy: 0\n  m_Compressed: 0\n  m_UseHighQualityCurve: 1\n  m_RotationCurves: []\n  m_CompressedRotationCurves: []\n  m_EulerCurves: []\n  m_PositionCurves: []\n  m_ScaleCurves: []\n  m_FloatCurves: []\n  m_PPtrCurves:\n  - curve:\n{keys}    attribute: m_Sprite\n    path: \n    classID: 212\n    script: {{fileID: 0}}\n  m_SampleRate: {fps}\n  m_WrapMode: 0\n  m_Bounds:\n    m_Center: {{x: 0, y: 0, z: 0}}\n    m_Extent: {{x: 0, y: 0, z: 0}}\n  m_ClipBindingConstant:\n    genericBindings:\n    - serializedVersion: 2\n      path: 0\n      attribute: 0\n      script: {{fileID: 0}}\n      typeID: 212\n      customType: 23\n      isPPtrCurve: 1\n      isIntCurve: 0\n      isSerializeReferenceCurve: 0\n    pptrCurveMapping:\n{refs}  m_AnimationClipSettings:\n    serializedVersion: 2\n    m_AdditiveReferencePoseClip: {{fileID: 0}}\n    m_AdditiveReferencePoseTime: 0\n    m_StartTime: 0\n    m_StopTime: {stop:.6}\n    m_OrientationOffsetY: 0\n    m_Level: 0\n    m_CycleOffset: 0\n    m_HasAdditiveReferencePose: 0\n    m_LoopTime: 1\n    m_LoopBlend: 0\n    m_LoopBlendOrientation: 0\n    m_LoopBlendPositionY: 0\n    m_LoopBlendPositionXZ: 0\n    m_KeepOriginalOrientation: 0\n    m_KeepOriginalPositionY: 1\n    m_KeepOriginalPositionXZ: 0\n    m_HeightFromFeet: 0\n    m_Mirror: 0\n  m_EditorCurves: []\n  m_EulerEditorCurves: []\n  m_HasGenericRootTransform: 0\n  m_HasMotionFloatCurves: 0\n  m_Events: []\n",
            name = a.name,
            fps = a.fps
        );
        let file = format!("{}.anim", a.name);
        let clip_meta = format!(
            "fileFormatVersion: 2\nguid: {}\nNativeFormatImporter:\n  externalObjects: {{}}\n  mainObjectFileID: 7400000\n  userData: \n  assetBundleName: \n  assetBundleVariant: \n",
            guid(&format!("krayumi-clip:{image}:{}", a.name))
        );
        out.push((format!("{file}.meta"), clip_meta));
        out.push((file, clip));
    }
    out
}

/// Writes the export for `target` into `dir` named after `stem`: the files written.
pub fn write(
    e: &mut Engine,
    s: &mut State,
    target: usize,
    dir: &Path,
    stem: &str,
) -> Result<Vec<PathBuf>, String> {
    let stem = safe_name(stem);
    if target == 3 {
        return super::lottie::write(e, s, dir, &stem);
    }
    if target == 4 {
        return super::rive::write(e, s, dir, &stem);
    }
    let k = s.game_export.scale.clamp(1, 4);
    let sheet = render(e, s, k)?;
    let (aw, ah, at) = pack(&sheet.sprites, 2);
    if aw > 16384 || ah > 16384 {
        return Err("the atlas would be bigger than 16384 pixels: export at a smaller size".into());
    }
    let png = atlas(&sheet.sprites, aw, ah, &at);
    let image = format!("{stem}.png");
    let mut wrote = Vec::new();
    let mut put = |name: &str, bytes: &[u8]| -> Result<(), String> {
        let p = dir.join(name);
        std::fs::write(&p, bytes).map_err(|x| x.to_string())?;
        wrote.push(p);
        Ok(())
    };
    let mut buf = Vec::new();
    {
        use image::ImageEncoder;
        image::codecs::png::PngEncoder::new(&mut buf)
            .write_image(&png, aw, ah, image::ExtendedColorType::Rgba8)
            .map_err(|x| x.to_string())?;
    }
    put(&image, &buf)?;
    match target {
        0 => put(
            &format!("{stem}.json"),
            serde_json::to_string_pretty(&texturepacker(&sheet, &image, aw, ah, &at))
                .unwrap_or_default()
                .as_bytes(),
        )?,
        1 => put(
            &format!("{stem}.tres"),
            godot(&sheet, &image, &at).as_bytes(),
        )?,
        _ => {
            for (name, text) in unity(&sheet, &image, ah, &at, s.pixel.on) {
                put(&name, text.as_bytes())?;
            }
        }
    }
    Ok(wrote)
}

/// The actions. Whether `name` was one.
pub fn apply(e: &mut Engine, s: &mut State, name: &str) -> bool {
    match name {
        OPEN => {
            s.game_export.open = true;
            if s.game_export.scale == 0 {
                s.game_export.scale = 1;
            }
            s.game_export.note.clear();
        }
        CLOSE => s.game_export.open = false,
        n if n.starts_with(DO) => {
            if let Ok(t) = n[DO.len()..].parse::<usize>() {
                s.game_export.target = t.min(TARGETS.len() - 1);
                super::files::ask_game_export(e, s);
            }
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sprite(w: u32, h: u32, ox: u32, oy: u32) -> Sprite {
        Sprite {
            rgba: vec![255; (w * h * 4) as usize],
            w,
            h,
            ox,
            oy,
        }
    }

    fn sheet() -> Sheet {
        Sheet {
            fw: 64,
            fh: 48,
            sprites: vec![
                sprite(20, 30, 10, 5),
                sprite(24, 30, 12, 6),
                sprite(10, 10, 0, 0),
            ],
            anims: vec![
                Anim {
                    name: "walk".into(),
                    fps: 12,
                    frames: vec![0, 1, 0, 1],
                },
                Anim {
                    name: "idle".into(),
                    fps: 8,
                    frames: vec![2],
                },
            ],
        }
    }

    #[test]
    fn trimming_keeps_where_the_paint_was() {
        let (w, h) = (16u32, 8u32);
        let mut px = vec![0u8; (w * h * 4) as usize];
        for (x, y) in [(3u32, 2u32), (9, 5)] {
            px[((y * w + x) * 4 + 3) as usize] = 255;
        }
        let t = trim(&px, w, h);
        assert_eq!((t.ox, t.oy, t.w, t.h), (3, 2, 7, 4));
        let empty = trim(&vec![0u8; (w * h * 4) as usize], w, h);
        assert_eq!((empty.w, empty.h), (1, 1));
    }

    #[test]
    fn packing_never_overlaps_and_fits_in_powers_of_two() {
        let sp: Vec<Sprite> = (0..40)
            .map(|i| sprite(5 + i % 13, 4 + (i * 7) % 19, 0, 0))
            .collect();
        let (w, h, at) = pack(&sp, 2);
        assert!(w.is_power_of_two() && h.is_power_of_two());
        for (i, a) in sp.iter().enumerate() {
            let (x, y) = at[i];
            assert!(x + a.w <= w && y + a.h <= h);
            for (j, b) in sp.iter().enumerate().skip(i + 1) {
                let (u, v) = at[j];
                let apart =
                    x + a.w + 2 <= u || u + b.w + 2 <= x || y + a.h + 2 <= v || v + b.h + 2 <= y;
                assert!(apart, "{i} and {j} overlap");
            }
        }
    }

    #[test]
    fn the_json_has_every_frame_and_animation() {
        let s = sheet();
        let (w, h, at) = pack(&s.sprites, 2);
        let j = texturepacker(&s, "hero.png", w, h, &at);
        assert_eq!(j["frames"].as_object().unwrap().len(), 3);
        assert_eq!(j["frames"]["frame_0001"]["spriteSourceSize"]["x"], 12);
        assert_eq!(j["frames"]["frame_0001"]["sourceSize"]["w"], 64);
        assert_eq!(j["animations"]["walk"].as_array().unwrap().len(), 4);
        assert_eq!(j["meta"]["frameTags"][1]["name"], "idle");
        assert_eq!(j["meta"]["image"], "hero.png");
    }

    #[test]
    fn godot_frames_name_their_regions_and_margins() {
        let s = sheet();
        let (_, _, at) = pack(&s.sprites, 2);
        let t = godot(&s, "hero.png", &at);
        assert!(t.starts_with("[gd_resource type=\"SpriteFrames\" load_steps=5 format=3]"));
        assert!(t.contains("path=\"hero.png\""));
        assert!(t.contains(&format!("region = Rect2({}, {}, 20, 30)", at[0].0, at[0].1)));
        assert!(t.contains("margin = Rect2(10, 5, 44, 18)"));
        assert!(t.contains("\"name\": &\"walk\""));
        assert!(t.contains("\"speed\": 12.0"));
        assert_eq!(t.matches("SubResource(\"AtlasTexture_0\")").count(), 2);
    }

    #[test]
    fn unity_clips_point_at_the_atlas_sprites() {
        let s = sheet();
        let (_, h, at) = pack(&s.sprites, 2);
        let files = unity(&s, "hero.png", h, &at, true);
        let names: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
        assert_eq!(
            names,
            [
                "hero.png.meta",
                "walk.anim.meta",
                "walk.anim",
                "idle.anim.meta",
                "idle.anim"
            ]
        );
        let meta = &files[0].1;
        let tex = meta.lines().find_map(|l| l.strip_prefix("guid: ")).unwrap();
        assert!(meta.contains("spriteMode: 2") && meta.contains("filterMode: 0"));
        // the rect from the bottom
        assert!(meta.contains(&format!("y: {}", h - at[0].1 - 30)));
        assert!(meta.contains("frame_0002: 21300004"));
        let walk = &files[2].1;
        assert!(walk.contains(&format!("{{fileID: 21300002, guid: {tex}, type: 3}}")));
        assert!(walk.contains("m_SampleRate: 12"));
        assert_eq!(walk.matches("- time:").count(), 4);
        // the pivot puts the uncut frame's middle where it was: (32 − 10) / 20, (30 − (24 − 5)) / 30
        assert!(meta.contains("pivot: {x: 1.10000, y: 0.36667}"));
    }

    #[test]
    fn every_target_writes_its_files_from_a_project() {
        use std::time::Instant;
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(96, 64);
        e.tick(&mut s, Instant::now());
        // a dot moving across on the first cel layer's drawings
        let li = s.sheet.tracks.iter().position(|t| t.kind == 'C').unwrap();
        let ds: Vec<u32> = s.sheet.tracks[li]
            .cels
            .iter()
            .map(|c| c.drawing)
            .filter(|d| *d != 0)
            .collect();
        for (k, d) in ds.iter().enumerate() {
            let mut px = vec![0u8; 96 * 64 * 4];
            for y in 20..30 {
                for x in (10 + k * 8)..(20 + k * 8) {
                    if x < 96 {
                        let i = (y * 96 + x) * 4;
                        px[i..i + 4].copy_from_slice(&[200, 40, 40, 255]);
                    }
                }
            }
            crate::shell::engine::frames::load_drawings(&mut e, &[*d]);
            e.painter.put_drawing(*d, &px);
        }
        s.game_export.scale = 2;
        let dir = crate::paths::test_root().join("games");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sheet = render(&mut e, &s, 2).unwrap();
        assert_eq!((sheet.fw, sheet.fh), (192, 128));
        assert!(!sheet.anims.is_empty());
        let total: usize = sheet.anims.iter().map(|a| a.frames.len()).sum();
        assert!(sheet.sprites.len() <= total, "the same picture kept once");
        for t in 0..4 {
            let files = write(&mut e, &mut s, t, &dir, "hero").unwrap();
            assert!(!files.is_empty());
            for f in &files {
                assert!(std::fs::metadata(f).unwrap().len() > 0, "{}", f.display());
            }
        }
        // the atlas opens as a picture
        let img = image::open(dir.join("hero.png")).unwrap();
        assert!(img.width().is_power_of_two());
        // the JSON names every frame; Godot and Unity files are there
        let j: Value =
            serde_json::from_slice(&std::fs::read(dir.join("hero.json")).unwrap()).unwrap();
        // (the last target written is Lottie, over the atlas JSON's name)
        assert_eq!(j["fr"], s.fps.max(1));
        assert!(j["layers"].as_array().is_some_and(|l| !l.is_empty()));
        assert!(
            std::fs::read_to_string(dir.join("hero.tres"))
                .unwrap()
                .contains("SpriteFrames")
        );
        assert!(dir.join("hero.png.meta").exists());
        // the demo's plain layers aren't vectors: said so
        assert!(
            s.game_export.note.contains("pictures"),
            "{}",
            s.game_export.note
        );
    }

    /// Writes sample exports for the engines themselves to open (CI's game export check):
    /// `KRAYUMI_GAME_OUT=dir cargo test -p krayumi-native writes_samples -- --ignored`.
    #[test]
    #[ignore]
    fn writes_samples_for_the_engines() {
        use std::time::Instant;
        let out =
            std::path::PathBuf::from(std::env::var("KRAYUMI_GAME_OUT").expect("KRAYUMI_GAME_OUT"));
        std::fs::create_dir_all(&out).unwrap();
        let mut s = State::demo();
        s.sheet.demo = false;
        let mut e = Engine::new(96, 64);
        e.tick(&mut s, Instant::now());
        let li = s.sheet.tracks.iter().position(|t| t.kind == 'C').unwrap();
        let ds: Vec<u32> = s.sheet.tracks[li]
            .cels
            .iter()
            .map(|c| c.drawing)
            .filter(|d| *d != 0)
            .collect();
        for (k, d) in ds.iter().enumerate() {
            let mut px = vec![0u8; 96 * 64 * 4];
            for y in 20..30 {
                for x in (10 + k * 8)..(20 + k * 8).min(96) {
                    let i = (y * 96 + x) * 4;
                    px[i..i + 4].copy_from_slice(&[200, 40, 40, 255]);
                }
            }
            crate::shell::engine::frames::load_drawings(&mut e, &[*d]);
            e.painter.put_drawing(*d, &px);
        }
        s.game_export.scale = 2;
        for t in 0..3 {
            write(&mut e, &mut s, t, &out, "hero").unwrap();
        }
        let sheet = render(&mut e, &s, 2).unwrap();
        let names: Vec<String> = sheet
            .anims
            .iter()
            .map(|a| format!("{} {}", a.name, a.frames.len()))
            .collect();
        std::fs::write(
            out.join("expected.txt"),
            format!("{} {}\n{}\n", sheet.fw, sheet.fh, names.join("\n")),
        )
        .unwrap();
    }
}
