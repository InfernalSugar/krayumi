//! Palette files (S18-T33): read Adobe swatch exchange (`.ase`), Photoshop swatches
//! (`.aco`), Procreate swatches (`.swatches`) and GIMP palettes (`.gpl`); write `.ase` and
//! `.gpl`. Written from the formats' public descriptions. Colours in other models (CMYK,
//! Lab, grey, HSB) are turned into RGB on the way in.

use std::io::Read;

/// A palette read from a file: its name and its named colours (RGB, 0–255).
#[derive(Debug, Clone, PartialEq)]
pub struct FilePalette {
    pub name: String,
    pub colours: Vec<(String, [u8; 3])>,
}

/// The palette file types read.
pub const READ_EXTS: [&str; 4] = ["ase", "aco", "swatches", "gpl"];

/// Whether `p` is a palette file this reads.
pub fn is_palette(p: &std::path::Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| READ_EXTS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Reads a palette file (its type from its extension); `name`: the file's name, for files
/// that don't carry one. Several palettes in one file (`.ase` groups, `.swatches` sets):
/// each its own.
pub fn read(path: &std::path::Path) -> Result<Vec<FilePalette>, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Palette".into());
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let got = match ext.as_str() {
        "ase" => read_ase(&bytes, &name),
        "aco" => read_aco(&bytes, &name),
        "swatches" => read_swatches(&bytes, &name),
        "gpl" => read_gpl(&String::from_utf8_lossy(&bytes), &name),
        _ => Err(format!("{ext} isn't a palette file Krayumi reads")),
    }?;
    let got: Vec<FilePalette> = got.into_iter().filter(|p| !p.colours.is_empty()).collect();
    if got.is_empty() {
        return Err("there are no colours in it".into());
    }
    Ok(got)
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// CMYK (0–1) as RGB, the simple way (no profile).
fn cmyk(c: f32, m: f32, y: f32, k: f32) -> [u8; 3] {
    [
        byte((1.0 - c) * (1.0 - k)),
        byte((1.0 - m) * (1.0 - k)),
        byte((1.0 - y) * (1.0 - k)),
    ]
}

/// CIE Lab (D50, L 0–100) as sRGB.
fn lab(l: f32, a: f32, b: f32) -> [u8; 3] {
    let fy = (l + 16.0) / 116.0;
    let fx = fy + a / 500.0;
    let fz = fy - b / 200.0;
    let inv = |t: f32| {
        if t > 6.0 / 29.0 {
            t * t * t
        } else {
            3.0 * (6.0f32 / 29.0).powi(2) * (t - 4.0 / 29.0)
        }
    };
    // D50 white
    let (x, y, z) = (0.9642 * inv(fx), inv(fy), 0.8249 * inv(fz));
    // XYZ (D50) to linear sRGB (Bradford-adapted)
    let r = 3.133_856 * x - 1.616_867 * y - 0.490_614_6 * z;
    let g = -0.978_768_4 * x + 1.916_142 * y + 0.033_454 * z;
    let bl = 0.071_945_3 * x - 0.228_991_4 * y + 1.405_243 * z;
    let gamma = |v: f32| {
        let v = v.clamp(0.0, 1.0);
        if v <= 0.0031308 {
            12.92 * v
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        }
    };
    [byte(gamma(r)), byte(gamma(g)), byte(gamma(bl))]
}

/// HSB (0–1 each) as RGB.
fn hsb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let c = crate::shell::panel::hsv_to_rgb(h.rem_euclid(1.0) * 360.0, s, v);
    [byte(c[0]), byte(c[1]), byte(c[2])]
}

struct Cursor<'a> {
    b: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let end = self.at.checked_add(n).filter(|e| *e <= self.b.len());
        let Some(end) = end else {
            return Err("the file ends too soon".into());
        };
        let s = &self.b[self.at..end];
        self.at = end;
        Ok(s)
    }
    fn u16(&mut self) -> Result<u16, String> {
        let s = self.take(2)?;
        Ok(u16::from_be_bytes([s[0], s[1]]))
    }
    fn u32(&mut self) -> Result<u32, String> {
        let s = self.take(4)?;
        Ok(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_bits(self.u32()?))
    }
    /// UTF-16 (big-endian), `n` units, a trailing 0 dropped.
    fn utf16(&mut self, n: usize) -> Result<String, String> {
        let s = self.take(n * 2)?;
        let units: Vec<u16> = s
            .chunks(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .take_while(|u| *u != 0)
            .collect();
        Ok(String::from_utf16_lossy(&units))
    }
}

/// Adobe swatch exchange: "ASEF", version, blocks (group start/end, colours).
pub fn read_ase(b: &[u8], name: &str) -> Result<Vec<FilePalette>, String> {
    let mut c = Cursor { b, at: 0 };
    if c.take(4)? != b"ASEF" {
        return Err("it isn't an Adobe swatch exchange file".into());
    }
    c.take(4)?; // version
    let n = c.u32()?;
    let mut out = vec![FilePalette {
        name: name.to_string(),
        colours: Vec::new(),
    }];
    let mut in_group = false;
    for _ in 0..n.min(100_000) {
        let kind = c.u16()?;
        let len = c.u32()? as usize;
        let start = c.at;
        match kind {
            0xC001 => {
                let nl = c.u16()? as usize;
                let gname = c.utf16(nl)?;
                out.push(FilePalette {
                    name: if gname.is_empty() {
                        name.to_string()
                    } else {
                        gname
                    },
                    colours: Vec::new(),
                });
                in_group = true;
            }
            0xC002 => in_group = false,
            0x0001 => {
                let nl = c.u16()? as usize;
                let cname = c.utf16(nl)?;
                let model = c.take(4)?.to_vec();
                let rgb = match &model[..] {
                    b"RGB " => [byte(c.f32()?), byte(c.f32()?), byte(c.f32()?)],
                    b"CMYK" => {
                        let (cc, m, y, k) = (c.f32()?, c.f32()?, c.f32()?, c.f32()?);
                        cmyk(cc, m, y, k)
                    }
                    b"LAB " => {
                        let (l, a, bb) = (c.f32()?, c.f32()?, c.f32()?);
                        // (stored as 0–1 for L)
                        lab(l * 100.0, a, bb)
                    }
                    b"Gray" => {
                        let g = byte(c.f32()?);
                        [g, g, g]
                    }
                    _ => {
                        c.at = start + len;
                        continue;
                    }
                };
                let target = if in_group { out.len() - 1 } else { 0 };
                let cname = if cname.is_empty() {
                    format!("Colour {}", out[target].colours.len() + 1)
                } else {
                    cname
                };
                out[target].colours.push((cname, rgb));
            }
            _ => {}
        }
        c.at = start + len;
        if c.at > b.len() {
            break;
        }
    }
    Ok(out)
}

/// Photoshop swatches: version 1 (numbers only), then version 2 (with names) if there.
pub fn read_aco(b: &[u8], name: &str) -> Result<Vec<FilePalette>, String> {
    let mut c = Cursor { b, at: 0 };
    let mut best: Vec<(String, [u8; 3])> = Vec::new();
    while c.at + 4 <= b.len() {
        let version = c.u16()?;
        if version != 1 && version != 2 {
            break;
        }
        let n = c.u16()? as usize;
        let mut cols = Vec::new();
        for k in 0..n {
            let space = c.u16()?;
            let w = [c.u16()?, c.u16()?, c.u16()?, c.u16()?];
            let mut cname = format!("Colour {}", k + 1);
            if version == 2 {
                c.take(2)?; // (always 0)
                let len = c.u16()? as usize;
                let s = c.utf16(len)?;
                if !s.is_empty() {
                    cname = s;
                }
            }
            let f = |v: u16| v as f32 / 65535.0;
            let rgb = match space {
                0 => [byte(f(w[0])), byte(f(w[1])), byte(f(w[2]))],
                1 => hsb(f(w[0]), f(w[1]), f(w[2])),
                2 => cmyk(1.0 - f(w[0]), 1.0 - f(w[1]), 1.0 - f(w[2]), 1.0 - f(w[3])),
                7 => lab(
                    w[0] as f32 / 100.0,
                    w[1] as i16 as f32 / 100.0,
                    w[2] as i16 as f32 / 100.0,
                ),
                8 => {
                    let g = byte(1.0 - w[0] as f32 / 10000.0);
                    [g, g, g]
                }
                _ => continue,
            };
            cols.push((cname, rgb));
        }
        // (version 2 has the names: it wins)
        if version == 2 || best.is_empty() {
            best = cols;
        }
    }
    if best.is_empty() && b.len() < 4 {
        return Err("it isn't a Photoshop swatches file".into());
    }
    Ok(vec![FilePalette {
        name: name.to_string(),
        colours: best,
    }])
}

/// Procreate swatches: a zip with `Swatches.json` (a palette, or a list of them), each
/// colour as hue, saturation, brightness (0–1); empty places are null.
pub fn read_swatches(b: &[u8], name: &str) -> Result<Vec<FilePalette>, String> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(b))
        .map_err(|_| "it isn't a Procreate swatches file")?;
    let mut text = String::new();
    {
        let mut f = z
            .by_name("Swatches.json")
            .map_err(|_| "there's no Swatches.json in it")?;
        f.by_ref()
            .take(16 << 20)
            .read_to_string(&mut text)
            .map_err(|e| e.to_string())?;
    }
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let list = match v {
        serde_json::Value::Array(a) => a,
        other => vec![other],
    };
    let mut out = Vec::new();
    for p in list {
        let pname = p
            .get("name")
            .and_then(|n| n.as_str())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or(name)
            .to_string();
        let mut cols = Vec::new();
        for s in p
            .get("swatches")
            .and_then(|s| s.as_array())
            .into_iter()
            .flatten()
        {
            if s.is_null() {
                continue;
            }
            let g = |k: &str| s.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
            let rgb = hsb(g("hue"), g("saturation"), g("brightness"));
            cols.push((format!("Colour {}", cols.len() + 1), rgb));
        }
        out.push(FilePalette {
            name: pname,
            colours: cols,
        });
    }
    Ok(out)
}

/// A GIMP palette: "GIMP Palette", "Name: …", then "R G B name" lines.
pub fn read_gpl(text: &str, name: &str) -> Result<Vec<FilePalette>, String> {
    let mut lines = text.lines();
    if !lines
        .next()
        .is_some_and(|l| l.trim_start_matches('\u{feff}').trim() == "GIMP Palette")
    {
        return Err("it isn't a GIMP palette".into());
    }
    let mut p = FilePalette {
        name: name.to_string(),
        colours: Vec::new(),
    };
    for l in lines {
        let l = l.trim();
        if let Some(n) = l.strip_prefix("Name:") {
            if !n.trim().is_empty() {
                p.name = n.trim().to_string();
            }
            continue;
        }
        if l.is_empty() || l.starts_with('#') || l.starts_with("Columns:") {
            continue;
        }
        let mut parts = l.split_whitespace();
        let mut num = || {
            parts
                .next()
                .and_then(|x| x.parse::<u16>().ok())
                .map(|v| v.min(255) as u8)
        };
        let (Some(r), Some(g), Some(b)) = (num(), num(), num()) else {
            continue;
        };
        let rest: Vec<&str> = parts.collect();
        let cname = if rest.is_empty() {
            format!("Colour {}", p.colours.len() + 1)
        } else {
            rest.join(" ")
        };
        p.colours.push((cname, [r, g, b]));
    }
    Ok(vec![p])
}

/// A palette as a GIMP palette.
pub fn write_gpl(p: &FilePalette) -> String {
    let mut s = format!(
        "GIMP Palette\nName: {}\nColumns: 8\n#\n",
        p.name.replace('\n', " ")
    );
    for (n, c) in &p.colours {
        s.push_str(&format!(
            "{:3} {:3} {:3}\t{}\n",
            c[0],
            c[1],
            c[2],
            n.replace('\n', " ")
        ));
    }
    s
}

/// A palette as an Adobe swatch exchange file (one group, RGB colours).
pub fn write_ase(p: &FilePalette) -> Vec<u8> {
    fn utf16z(s: &str) -> Vec<u8> {
        let mut v = Vec::new();
        let units: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
        v.extend((units.len() as u16).to_be_bytes());
        for u in units {
            v.extend(u.to_be_bytes());
        }
        v
    }
    let mut out = b"ASEF".to_vec();
    out.extend(1u16.to_be_bytes());
    out.extend(0u16.to_be_bytes());
    out.extend((p.colours.len() as u32 + 2).to_be_bytes());
    let block = |out: &mut Vec<u8>, kind: u16, body: Vec<u8>| {
        out.extend(kind.to_be_bytes());
        out.extend((body.len() as u32).to_be_bytes());
        out.extend(body);
    };
    block(&mut out, 0xC001, utf16z(&p.name));
    for (n, c) in &p.colours {
        let mut body = utf16z(n);
        body.extend(b"RGB ");
        for v in c {
            body.extend((*v as f32 / 255.0).to_bits().to_be_bytes());
        }
        body.extend(2u16.to_be_bytes()); // normal (not global or spot)
        block(&mut out, 0x0001, body);
    }
    block(&mut out, 0xC002, Vec::new());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fox() -> FilePalette {
        FilePalette {
            name: "Fox".into(),
            colours: vec![
                ("Fur".into(), [232, 73, 47]),
                ("Belly".into(), [255, 240, 220]),
                ("Nose".into(), [22, 22, 26]),
            ],
        }
    }

    #[test]
    fn ase_and_gpl_round_trip() {
        let p = fox();
        let back = read_ase(&write_ase(&p), "x").unwrap();
        // (the colours are in the group, not the loose list)
        let got: Vec<_> = back.into_iter().filter(|x| !x.colours.is_empty()).collect();
        assert_eq!(got, std::slice::from_ref(&p));
        assert_eq!(read_gpl(&write_gpl(&p), "x").unwrap(), [p]);
    }

    #[test]
    fn a_gimp_palette_as_gimp_writes_it() {
        let t = "GIMP Palette\nName: Sunset\nColumns: 4\n#\n255   0   0\tRed\n  0 128 255 Sky blue\n12 12 12\n";
        let p = &read_gpl(t, "file").unwrap()[0];
        assert_eq!(p.name, "Sunset");
        assert_eq!(
            p.colours,
            [
                ("Red".to_string(), [255, 0, 0]),
                ("Sky blue".to_string(), [0, 128, 255]),
                ("Colour 3".to_string(), [12, 12, 12])
            ]
        );
        assert!(read_gpl("not a palette", "x").is_err());
    }

    #[test]
    fn photoshop_swatches_with_names_rgb_cmyk_and_grey() {
        let mut b = Vec::new();
        let colour = |b: &mut Vec<u8>, space: u16, w: [u16; 4]| {
            b.extend(space.to_be_bytes());
            for v in w {
                b.extend(v.to_be_bytes());
            }
        };
        // version 1: two colours, no names
        b.extend(1u16.to_be_bytes());
        b.extend(3u16.to_be_bytes());
        colour(&mut b, 0, [65535, 0, 0, 0]);
        colour(&mut b, 2, [65535, 0, 65535, 65535]); // CMYK: magenta 100%
        colour(&mut b, 8, [5000, 0, 0, 0]); // grey 50%
        // version 2: the same with names
        b.extend(2u16.to_be_bytes());
        b.extend(3u16.to_be_bytes());
        for (space, w, name) in [
            (0u16, [65535, 0, 0, 0], "Red"),
            (2, [65535, 0, 65535, 65535], "Magenta"),
            (8, [5000, 0, 0, 0], "Grey"),
        ] {
            colour(&mut b, space, w);
            b.extend(0u16.to_be_bytes());
            let u: Vec<u16> = name.encode_utf16().chain([0]).collect();
            b.extend((u.len() as u16).to_be_bytes());
            for x in u {
                b.extend(x.to_be_bytes());
            }
        }
        let p = &read_aco(&b, "Swatches").unwrap()[0];
        assert_eq!(p.colours[0], ("Red".into(), [255, 0, 0]));
        assert_eq!(p.colours[1], ("Magenta".into(), [255, 0, 255]));
        assert_eq!(p.colours[2].1, [128, 128, 128]);
    }

    #[test]
    fn procreate_swatches_and_lab() {
        use std::io::Write;
        let mut zb = Vec::new();
        {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(&mut zb));
            z.start_file("Swatches.json", zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(
                br#"[{"name":"Leaves","swatches":[{"hue":0.3333333,"saturation":1,"brightness":1,"alpha":1,"colorSpace":0},null,{"hue":0,"saturation":0,"brightness":0.5}]}]"#,
            )
            .unwrap();
            z.finish().unwrap();
        }
        let p = &read_swatches(&zb, "file").unwrap()[0];
        assert_eq!(p.name, "Leaves");
        assert_eq!(p.colours.len(), 2, "empty places skipped");
        assert_eq!(p.colours[0].1, [0, 255, 0]);
        assert_eq!(p.colours[1].1, [128, 128, 128]);
        // Lab: white and a mid grey
        assert_eq!(lab(100.0, 0.0, 0.0), [255, 255, 255]);
        let g = lab(53.585, 0.0, 0.0);
        assert!((g[0] as i32 - 128).abs() <= 1, "{g:?}");
    }

    #[test]
    fn a_file_that_isnt_one_says_so() {
        assert!(read_ase(b"PK\x03\x04", "x").is_err());
        assert!(read_swatches(b"not a zip", "x").is_err());
        assert!(
            read_ase(b"ASEF\0\x01\0\0\0\0\0\x05\x00\x01", "x").is_err(),
            "cut short"
        );
    }
}
