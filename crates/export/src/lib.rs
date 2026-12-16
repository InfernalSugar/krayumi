//! Writing an animation out (the current app's and the native app's exports): frames come
//! here one after another, rendered elsewhere; this end writes them as a PNG sequence, a GIF, an APNG, or a
//! video through ffmpeg (MP4 / H.264, ProRes 4444 with alpha, WebM / VP9).
//!
//! A frame comes with how many output frames it's held for (`repeat`), so a drawing on
//! twos crosses over once. GIF and APNG keep a held frame as one frame shown longer;
//! a PNG sequence and video write it out each time.
//!
//! The pixels are in the project's colour space ([`Spec::space`]), and files say so: an
//! sRGB project's PNGs carry an sRGB chunk and its videos sRGB / BT.709 colour tags; a
//! Display P3 project's files carry a Display P3 ICC profile (PNG `iCCP` and `cICP`, JPEG,
//! WebP, TIFF, PDF, PSD) and its videos P3 primaries (SMPTE 432). A GIF can't say, so a P3
//! project's GIF is converted to sRGB. Text about the work (software, author, credits) goes into PNGs as
//! `tEXt` chunks and into videos as metadata; GIFs get none.

pub mod one_bit;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};

use serde::{Deserialize, Serialize};

pub use colour::Space;

pub mod aseprite_read;
pub mod clip_read;
pub mod descriptor;
pub mod effects;
pub mod gif_read;
pub mod kra_read;
pub mod pdf_read;
pub mod procreate_read;
pub mod procreate_write;
pub mod profile;
pub mod psd;
pub mod psd_gradient;
pub mod psd_read;
pub mod psd_text;
pub use krayumi_sqlite_read as sqlite_read;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Png,
    Gif,
    Apng,
    Mp4,
    Prores,
    Webm,
    /// a Photoshop file of one frame, with its layers ([`psd`]; not written by [`Job`])
    Psd,
    /// JPEG pictures (numbered, as PNG), opaque, at the quality's level
    Jpeg,
    /// WebP pictures (numbered, lossless, with transparency)
    Webp,
    /// TIFF pictures (numbered, RGBA, uncompressed: any app reads them)
    Tiff,
    /// one PDF with a page a frame (an animation's or a comic's pages as one document)
    Pdf,
    /// a comic book archive (CBZ): a zip of numbered PNG pages, a page a drawing, on white,
    /// as comic readers open them
    Cbz,
    /// AVIF pictures (numbered, as PNG): small files with transparency, at the quality's
    /// level
    Avif,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Png | Format::Apng => "png",
            Format::Gif => "gif",
            Format::Mp4 => "mp4",
            Format::Prores => "mov",
            Format::Webm => "webm",
            Format::Psd => "psd",
            Format::Jpeg => "jpg",
            Format::Webp => "webp",
            Format::Tiff => "tif",
            Format::Pdf => "pdf",
            Format::Cbz => "cbz",
            Format::Avif => "avif",
        }
    }

    /// Written as a numbered picture a frame.
    pub fn is_sequence(self) -> bool {
        matches!(
            self,
            Format::Png | Format::Jpeg | Format::Webp | Format::Tiff | Format::Avif
        )
    }
}

impl Quality {
    /// JPEG's quality (1–100) at this level.
    fn jpeg(self) -> u8 {
        match self {
            Quality::Best => 95,
            Quality::Good => 88,
            Quality::Small => 75,
        }
    }

    /// AVIF's quality (1–100) at this level.
    fn avif(self) -> u8 {
        match self {
            Quality::Best => 90,
            Quality::Good => 80,
            Quality::Small => 62,
        }
    }
}

/// A picture (straight RGBA8, `w`×`h`, in `space`) as `format`'s file bytes: JPEG
/// (opaque), WebP (lossless) or TIFF, with the space's profile where it isn't sRGB. PNG
/// and the others are written elsewhere.
pub fn encode_still(
    format: Format,
    rgba: &[u8],
    w: u32,
    h: u32,
    quality: Quality,
    space: Space,
) -> Result<Vec<u8>, String> {
    if rgba.len() != (w * h * 4) as usize {
        return Err(format!("a picture of {} bytes for {w}×{h}", rgba.len()));
    }
    match format {
        Format::Jpeg => {
            if w > 65535 || h > 65535 {
                return Err("too big for a JPEG".into());
            }
            let rgb: Vec<u8> = over_white(rgba)
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2]])
                .collect();
            let mut out = Vec::new();
            let mut enc =
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.jpeg());
            if !space.is_srgb() {
                use image::ImageEncoder;
                enc.set_icc_profile(space.icc().to_vec())
                    .map_err(|e| e.to_string())?;
            }
            enc.encode(&rgb, w, h, image::ExtendedColorType::Rgb8)
                .map_err(|e| e.to_string())?;
            Ok(out)
        }
        Format::Webp => {
            if w > 16383 || h > 16383 {
                return Err("too big for a WebP".into());
            }
            let mut out = Vec::new();
            let mut enc = image_webp::WebPEncoder::new(&mut out);
            if !space.is_srgb() {
                enc.set_icc_profile(space.icc().to_vec());
            }
            enc.encode(rgba, w, h, image_webp::ColorType::Rgba8)
                .map_err(|e| e.to_string())?;
            Ok(out)
        }
        Format::Tiff => Ok(tiff_rgba(
            rgba,
            w,
            h,
            (!space.is_srgb()).then(|| space.icc()),
        )),
        Format::Avif => {
            use image::ImageEncoder;
            // (the encoder writes sRGB's tags: other spaces' colours are turned into it)
            let mut px = rgba.to_vec();
            if !space.is_srgb() {
                colour::convert_rgba8(&mut px, space, Space::Srgb);
            }
            let mut out = Vec::new();
            // (speed 6 of 1–10: a still in a second or two, near the slow speeds' size)
            image::codecs::avif::AvifEncoder::new_with_speed_quality(&mut out, 6, quality.avif())
                .write_image(&px, w, h, image::ExtendedColorType::Rgba8)
                .map_err(|e| e.to_string())?;
            Ok(out)
        }
        _ => Err(format!("{format:?} isn't written as a still")),
    }
}

/// A baseline TIFF: one strip of straight RGBA8, uncompressed, unassociated alpha, and an
/// ICC profile if one is given.
fn tiff_rgba(rgba: &[u8], w: u32, h: u32, icc: Option<&[u8]>) -> Vec<u8> {
    tiff4(rgba, w, h, icc, false, 8)
}

/// A TIFF of straight RGBA16 (little-endian bytes, as the file is), with the space's
/// profile where it isn't sRGB: a 16-bit project's pictures.
pub fn tiff_rgba16(rgba16: &[u8], w: u32, h: u32, space: Space) -> Vec<u8> {
    tiff4(
        rgba16,
        w,
        h,
        (!space.is_srgb()).then(|| space.icc()),
        false,
        16,
    )
}

/// A baseline TIFF of CMYK8 (four inks a pixel, no transparency: print), with the press's
/// ICC profile: what printers take.
pub fn tiff_cmyk(cmyk: &[u8], w: u32, h: u32, icc: &[u8]) -> Vec<u8> {
    tiff4(cmyk, w, h, Some(icc), true, 8)
}

/// Four samples a pixel (8 or 16 bits each), one strip: RGBA (straight alpha) or CMYK
/// (separated).
fn tiff4(rgba: &[u8], w: u32, h: u32, icc: Option<&[u8]>, cmyk: bool, bits: u16) -> Vec<u8> {
    let entries: u16 = 13 + icc.is_some() as u16;
    let ifd = 8u32;
    let after = ifd + 2 + entries as u32 * 12 + 4;
    let bits_at = after;
    let res_at = bits_at + 8;
    let icc_at = res_at + 8;
    // (the strip starts on a word boundary)
    let data_at = (icc_at + icc.map_or(0, |p| p.len() as u32) + 3) & !3;
    let mut out = Vec::with_capacity(data_at as usize + rgba.len());
    out.extend_from_slice(b"II*\0");
    out.extend_from_slice(&ifd.to_le_bytes());
    out.extend_from_slice(&entries.to_le_bytes());
    let mut entry = |tag: u16, kind: u16, count: u32, value: u32| {
        out.extend_from_slice(&tag.to_le_bytes());
        out.extend_from_slice(&kind.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&value.to_le_bytes());
    };
    const SHORT: u16 = 3;
    const LONG: u16 = 4;
    const RATIONAL: u16 = 5;
    entry(256, LONG, 1, w); // width
    entry(257, LONG, 1, h); // height
    entry(258, SHORT, 4, bits_at); // bits per sample: 8 (or 16) each
    entry(259, SHORT, 1, 1); // no compression
    entry(262, SHORT, 1, if cmyk { 5 } else { 2 }); // RGB, or separated (inks)
    entry(273, LONG, 1, data_at); // where the strip is
    entry(277, SHORT, 1, 4); // samples per pixel
    entry(278, LONG, 1, h); // rows per strip
    entry(279, LONG, 1, rgba.len() as u32); // the strip's bytes
    entry(282, RATIONAL, 1, res_at); // 72 per inch across
    entry(283, RATIONAL, 1, res_at); // and down
    entry(296, SHORT, 1, 2); // (per inch)
    if cmyk {
        entry(332, SHORT, 1, 1); // the inks: CMYK
    } else {
        entry(338, SHORT, 1, 2); // extra sample: unassociated alpha
    }
    if let Some(p) = icc {
        const UNDEFINED: u16 = 7;
        entry(34675, UNDEFINED, p.len() as u32, icc_at); // the ICC profile
    }
    out.extend_from_slice(&0u32.to_le_bytes()); // no next directory
    for _ in 0..4 {
        out.extend_from_slice(&bits.to_le_bytes());
    }
    out.extend_from_slice(&72u32.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    if let Some(p) = icc {
        out.extend_from_slice(p);
    }
    out.resize(data_at as usize, 0);
    out.extend_from_slice(rgba);
    out
}

/// A PDF with a page a picture (each straight RGBA8, `w`×`h`; a page `w`×`h` px at 96 per
/// inch): the colour deflated, transparency as a soft mask over white paper.
pub struct PdfPages {
    w: u32,
    h: u32,
    /// the pictures' colour space (not sRGB: an ICC-based colour space with its profile)
    space: Space,
    /// each page's picture: deflated RGB (CMYK for print), and deflated alpha if any of it
    /// is see-through
    pages: Vec<(Vec<u8>, Option<Vec<u8>>)>,
    /// for print: the press's ICC profile and its name (the pages are CMYK, and the file says
    /// which press it's made for: an output intent, as PDF/X has)
    cmyk: Option<(Vec<u8>, String)>,
    /// the page's size on paper (points) when not 96 pixels an inch: a printed sheet
    points: Option<(f64, f64)>,
}

/// A4 portrait, in points.
pub const A4_POINTS: (f64, f64) = (595.28, 841.89);

impl PdfPages {
    /// The same pages printed this size (points; a picture stretched to fill it): a sheet
    /// drawn at any resolution comes out A4.
    pub fn on_paper(mut self, points: (f64, f64)) -> PdfPages {
        self.points = Some(points);
        self
    }

    pub fn new(w: u32, h: u32, space: Space) -> PdfPages {
        PdfPages {
            w,
            h,
            space,
            pages: Vec::new(),
            cmyk: None,
            points: None,
        }
    }

    /// A PDF for print: its pages are CMYK for the press `icc` (named `name`), added with
    /// [`PdfPages::add_cmyk`].
    pub fn for_print(w: u32, h: u32, icc: &[u8], name: &str) -> PdfPages {
        PdfPages {
            w,
            h,
            space: Space::Srgb,
            pages: Vec::new(),
            cmyk: Some((icc.to_vec(), name.to_string())),
            points: None,
        }
    }

    /// A page of CMYK8 (four inks a pixel, `w`×`h`; on paper, nothing see-through).
    pub fn add_cmyk(&mut self, cmyk: &[u8]) {
        self.pages
            .push((miniz_oxide::deflate::compress_to_vec_zlib(cmyk, 6), None));
    }

    pub fn add(&mut self, rgba: &[u8]) {
        let rgb: Vec<u8> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        let alpha: Vec<u8> = rgba.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
        let opaque = alpha.iter().all(|&a| a == 255);
        let z = |b: &[u8]| miniz_oxide::deflate::compress_to_vec_zlib(b, 6);
        self.pages.push((z(&rgb), (!opaque).then(|| z(&alpha))));
    }

    /// How many pages so far.
    pub fn len(&self) -> usize {
        self.pages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }

    /// The document's bytes.
    pub fn finish(&self, meta: &[(String, String)]) -> Vec<u8> {
        let mut out: Vec<u8> = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
        let mut offsets: Vec<usize> = Vec::new();
        // objects: 1 catalog, 2 pages, 3 info; then a page's: page, contents, image, mask
        let n = self.pages.len();
        let page_id = |i: usize| 4 + i * 4;
        let (pw, ph) = self
            .points
            .unwrap_or((self.w as f64 * 0.75, self.h as f64 * 0.75));
        let obj = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, id: usize, body: &[u8]| {
            if offsets.len() < id {
                offsets.resize(id, 0);
            }
            offsets[id - 1] = out.len();
            out.extend_from_slice(format!("{id} 0 obj\n").as_bytes());
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        };
        // the colour space's profile, after the pages' objects
        let profile_id = page_id(n);
        // (text as PDF strings: UTF-16 with its byte-order mark, so any letter keeps)
        let text = |s: &str| -> String {
            let hex: String = std::iter::once(0xFEFFu16)
                .chain(s.encode_utf16().filter(|&u| u >= 0x20))
                .map(|u| format!("{u:04X}"))
                .collect();
            format!("<{hex}>")
        };
        let catalog = match &self.cmyk {
            // for print: which press it's made for (an output intent, with its profile)
            Some((_, name)) => format!(
                "<< /Type /Catalog /Pages 2 0 R /OutputIntents [<< /Type /OutputIntent /S /GTS_PDFX /OutputConditionIdentifier {0} /Info {0} /DestOutputProfile {profile_id} 0 R >>] >>",
                text(name)
            ),
            None => "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        };
        obj(&mut out, &mut offsets, 1, catalog.as_bytes());
        let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", page_id(i))).collect();
        obj(
            &mut out,
            &mut offsets,
            2,
            format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")).as_bytes(),
        );
        let mut info = String::from("<< /Producer (Krayumi)");
        for (k, v) in meta {
            let key = match k.as_str() {
                "Author" => "Author",
                "Title" => "Title",
                "Copyright" => "Subject",
                _ => continue,
            };
            info.push_str(&format!(" /{key} {}", text(v)));
        }
        info.push_str(" >>");
        obj(&mut out, &mut offsets, 3, info.as_bytes());
        // (sRGB: plain device RGB, as before)
        let rgb_space = if self.cmyk.is_none() && self.space.is_srgb() {
            "/DeviceRGB".to_string()
        } else {
            format!("[/ICCBased {profile_id} 0 R]")
        };
        for (i, (rgb, alpha)) in self.pages.iter().enumerate() {
            let p = page_id(i);
            let (contents, image, mask) = (p + 1, p + 2, p + 3);
            obj(
                &mut out,
                &mut offsets,
                p,
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.2} {ph:.2}] /Contents {contents} 0 R /Resources << /XObject << /Im {image} 0 R >> >> >>"
                )
                .as_bytes(),
            );
            // white paper, then the picture over it
            // (in a print PDF, paper is no ink)
            let paper = if self.cmyk.is_some() {
                "0 0 0 0 k"
            } else {
                "1 1 1 rg"
            };
            let draw =
                format!("{paper} 0 0 {pw:.2} {ph:.2} re f q {pw:.2} 0 0 {ph:.2} 0 0 cm /Im Do Q");
            obj(
                &mut out,
                &mut offsets,
                contents,
                format!("<< /Length {} >>\nstream\n{draw}\nendstream", draw.len()).as_bytes(),
            );
            let smask = if alpha.is_some() {
                format!(" /SMask {mask} 0 R")
            } else {
                String::new()
            };
            let mut body = format!(
                "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace {rgb_space} /BitsPerComponent 8 /Filter /FlateDecode /Length {}{smask} >>\nstream\n",
                self.w,
                self.h,
                rgb.len()
            )
            .into_bytes();
            body.extend_from_slice(rgb);
            body.extend_from_slice(b"\nendstream");
            obj(&mut out, &mut offsets, image, &body);
            let mbody = match alpha {
                Some(a) => {
                    let mut b = format!(
                        "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n",
                        self.w,
                        self.h,
                        a.len()
                    )
                    .into_bytes();
                    b.extend_from_slice(a);
                    b.extend_from_slice(b"\nendstream");
                    b
                }
                // (an unused object keeps the numbering even)
                None => b"null".to_vec(),
            };
            obj(&mut out, &mut offsets, mask, &mbody);
        }
        if self.cmyk.is_some() || !self.space.is_srgb() {
            let (profile, n, alt) = match &self.cmyk {
                Some((p, _)) => (&p[..], 4, "/DeviceCMYK"),
                None => (self.space.icc(), 3, "/DeviceRGB"),
            };
            let icc = miniz_oxide::deflate::compress_to_vec_zlib(profile, 9);
            let mut body = format!(
                "<< /N {n} /Alternate {alt} /Filter /FlateDecode /Length {} >>\nstream\n",
                icc.len()
            )
            .into_bytes();
            body.extend_from_slice(&icc);
            body.extend_from_slice(b"\nendstream");
            obj(&mut out, &mut offsets, profile_id, &body);
        }
        let xref = out.len();
        let count = offsets.len() + 1;
        out.extend_from_slice(format!("xref\n0 {count}\n0000000000 65535 f \n").as_bytes());
        for o in &offsets {
            out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {count} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{xref}\n%%EOF\n"
            )
            .as_bytes(),
        );
        out
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Spec {
    pub format: Format,
    /// where it goes (a PNG sequence: the first file's name; the others are numbered)
    pub path: String,
    pub width: u32,
    pub height: u32,
    /// video: the frames come at this size and FFmpeg scales them to `width` × `height`
    /// (None: they come at that size)
    #[serde(default)]
    pub input: Option<(u32, u32)>,
    pub fps: u32,
    /// keep transparency (PNG, GIF, APNG, ProRes, WebM); otherwise frames are opaque
    #[serde(default)]
    pub transparent: bool,
    /// distinct frames to come (APNG needs the count up front)
    pub frames: u32,
    /// output frames in all (for numbering a PNG sequence)
    #[serde(default)]
    pub total: u32,
    /// play once instead of looping (GIF, APNG)
    #[serde(default)]
    pub once: bool,
    /// the sound (a WAV file) to put in a video, if any
    #[serde(skip)]
    pub audio: Option<PathBuf>,
    /// video: how hard to squeeze (smaller files, softer lines)
    #[serde(default)]
    pub quality: Quality,
    /// what to write into the file about the work: (key, text), e.g. ("Author", "Ana")
    #[serde(default)]
    pub meta: Vec<(String, String)>,
    /// pictures (PNG): how many of their pixels make an inch in print, written into them
    /// (None: nothing said)
    #[serde(default)]
    pub dpi: Option<f64>,
    /// Videos: encode faster and with far less memory. MP4: x264's medium preset, sliced
    /// threads, two B-frames and references, a 5-frame lookahead (past 1080p: one reference,
    /// no B-frames or lookahead; 4K from YUV: 22 ms a frame and 0.33 GB in our exports,
    /// against 60 ms and 2 GB; files bigger at the same quality). WebM:
    /// no frames held back and four threads (VP9 `lag-in-frames` 0, `threads` 4: 1080p
    /// 0.27 GB instead of 0.35, 4K 0.86 GB instead of 1.1)
    #[serde(default)]
    pub lean: bool,
    /// Videos: frames come as YUV 4:2:0 (BT.709, limited range: [`rgba_to_yuv420`]) rather
    /// than RGBA, 2.7 times smaller through the pipe and in FFmpeg's queues
    #[serde(default)]
    pub yuv: bool,
    /// run FFmpeg at a lower priority than the app (the app's window stays smooth while it
    /// encodes on every core)
    #[serde(default)]
    pub background: bool,
    /// the colour space the frames are in (the project's): files are tagged with it; a GIF
    /// (which can't say) gets sRGB
    #[serde(default)]
    pub space: Space,
    /// for print (TIFF and PDF only): the pictures turned into a press's CMYK
    #[serde(default)]
    pub print: Option<PrintSpec>,
    /// black and white for print (PNG and TIFF only): 1 bit a pixel at a printer's
    /// resolution ([`one_bit`])
    #[serde(default)]
    pub one_bit: Option<one_bit::OneBit>,
}

/// An export for print: which press (its CMYK profile) and how colours it can't print are
/// brought inside what it can.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintSpec {
    /// a press that comes with the app ("fogra39", "gracol", "swop"; [`colour::print::Press`])
    #[serde(default)]
    pub press: String,
    /// or the printer's own profile: an `.icc` / `.icm` file
    #[serde(default)]
    pub profile: Option<String>,
    /// colours the press can print stay exactly (flat art); otherwise the whole picture is
    /// squeezed in (paintings, photos)
    #[serde(default)]
    pub relative: bool,
}

impl PrintSpec {
    /// The press, ready for pictures in `space`.
    pub fn make(&self, space: Space) -> Result<colour::print::Print, String> {
        use colour::print::{Intent, Press, Print};
        let intent = if self.relative {
            Intent::Relative
        } else {
            Intent::Perceptual
        };
        match &self.profile {
            Some(path) => {
                let bytes = std::fs::read(path).map_err(|e| format!("the profile: {e}"))?;
                Print::new(&bytes, space, intent)
            }
            None => {
                let press = Press::from_id(&self.press).ok_or("not a press the app knows")?;
                Ok(Print::press(press, space, intent))
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    #[default]
    Best,
    Good,
    Small,
}

impl Quality {
    /// x264's and VP9's constant quality (lower is better)
    fn crf(self, format: Format) -> u32 {
        match (format, self) {
            (Format::Webm, Quality::Best) => 28,
            (Format::Webm, Quality::Good) => 33,
            (Format::Webm, Quality::Small) => 40,
            (_, Quality::Best) => 16,
            (_, Quality::Good) => 20,
            (_, Quality::Small) => 26,
        }
    }
}

/// PNG's keywords are Latin-1, 1–79 characters; text goes in as Latin-1 where it can.
fn png_text(key: &str, text: &str) -> Option<(String, String)> {
    let key: String = key
        .chars()
        .filter(|c| (' '..='~').contains(c))
        .take(79)
        .collect();
    let text: String = text
        .chars()
        .map(|c| if (c as u32) < 256 { c } else { '?' })
        .collect();
    (!key.trim().is_empty()).then_some((key, text))
}

/// A PNG encoder's colour and text: sRGB (other spaces are tagged by [`png_header`]),
/// and the work's metadata.
/// Says in a PNG how many of its pixels make an inch (its `pHYs`, pixels a metre).
fn png_dpi<W: Write>(enc: &mut png::Encoder<'_, W>, dpi: Option<f64>) {
    if let Some(d) = dpi.filter(|d| d.is_finite() && *d > 0.0) {
        let ppm = (d / 0.0254).round() as u32;
        enc.set_pixel_dims(Some(png::PixelDimensions {
            xppu: ppm,
            yppu: ppm,
            unit: png::Unit::Meter,
        }));
    }
}

/// How many pixels make an inch, as a PNG says (its `pHYs` in metres), if it does.
pub fn png_dpi_of(bytes: &[u8]) -> Option<f64> {
    let r = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .ok()?;
    let d = r.info().pixel_dims?;
    (d.unit == png::Unit::Meter && d.xppu > 0).then_some(d.xppu as f64 * 0.0254)
}

fn tag_png<W: Write>(enc: &mut png::Encoder<'_, W>, meta: &[(String, String)], space: Space) {
    if space.is_srgb() {
        enc.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    }
    for (k, v) in meta {
        if let Some((k, v)) = png_text(k, v) {
            let _ = enc.add_text_chunk(k, v);
        }
    }
}

/// The chunks a PNG in `space` carries to say so, other than sRGB's own: `cICP` (the
/// space's code points, which newer readers prefer) and `iCCP` (its profile, which every
/// colour-managed reader knows). Each is (type, data).
pub fn png_space_chunks(space: Space) -> Vec<([u8; 4], Vec<u8>)> {
    if space.is_srgb() {
        return Vec::new();
    }
    let (p, t, m) = space.cicp();
    // (full range)
    let cicp = vec![p, t, m, 1];
    // a profile's name (Latin-1, 1–79), a zero, the compression (0: zlib), the profile
    let mut iccp = space.label().as_bytes().to_vec();
    iccp.extend([0, 0]);
    iccp.extend(miniz_oxide::deflate::compress_to_vec_zlib(space.icc(), 9));
    vec![(*b"cICP", cicp), (*b"iCCP", iccp)]
}

/// `enc`'s header written, with `space`'s chunks after it.
fn png_header<W: Write>(enc: png::Encoder<'_, W>, space: Space) -> Result<png::Writer<W>, String> {
    let mut wr = enc.write_header().map_err(|e| e.to_string())?;
    for (kind, data) in png_space_chunks(space) {
        wr.write_chunk(png::chunk::ChunkType(kind), &data)
            .map_err(|e| e.to_string())?;
    }
    Ok(wr)
}

/// One PNG picture (straight RGBA8, `w`×`h`, in `space`) written to `path`, tagged with
/// its colour space and the work's text: for files written one by one (a layer's frames).
pub fn write_png(
    path: &Path,
    rgba: &[u8],
    w: u32,
    h: u32,
    meta: &[(String, String)],
    space: Space,
) -> Result<(), String> {
    let f = File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(BufWriter::new(f), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    tag_png(&mut enc, meta, space);
    let mut wr = png_header(enc, space)?;
    wr.write_image_data(rgba).map_err(|e| e.to_string())?;
    wr.finish().map_err(|e| e.to_string())
}

/// One 16-bit PNG picture (straight RGBA16 as little-endian bytes, `w`×`h`, in `space`)
/// written to `path`, tagged as [`write_png`] tags them.
pub fn write_png16(
    path: &Path,
    rgba16: &[u8],
    w: u32,
    h: u32,
    meta: &[(String, String)],
    space: Space,
) -> Result<(), String> {
    std::fs::write(path, png16_bytes(rgba16, w, h, meta, space, None)?).map_err(|e| e.to_string())
}

/// A 16-bit PNG's bytes (PNG keeps samples big-endian).
fn png16_bytes(
    rgba16: &[u8],
    w: u32,
    h: u32,
    meta: &[(String, String)],
    space: Space,
    dpi: Option<f64>,
) -> Result<Vec<u8>, String> {
    if rgba16.len() != (w * h * 8) as usize {
        return Err(format!("a picture of {} bytes for {w}×{h}", rgba16.len()));
    }
    let be: Vec<u8> = rgba16
        .as_chunks::<2>()
        .0
        .iter()
        .flat_map(|b| [b[1], b[0]])
        .collect();
    let mut bytes = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut bytes, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Sixteen);
        enc.set_compression(png::Compression::Fast);
        tag_png(&mut enc, meta, space);
        png_dpi(&mut enc, dpi);
        let mut wr = png_header(enc, space)?;
        wr.write_image_data(&be).map_err(|e| e.to_string())?;
    }
    Ok(bytes)
}

enum Writer {
    Png {
        stem: PathBuf,
        digits: usize,
        n: u32,
        written: Vec<PathBuf>,
    },
    Gif {
        enc: Box<gif::Encoder<BufWriter<File>>>,
        /// time so far, in output frames and in GIF hundredths (to spread rounding)
        frames: u64,
        cs: u64,
    },
    Apng {
        enc: Box<png::StreamWriter<'static, BufWriter<File>>>,
    },
    Video {
        child: Child,
        stdin: Option<ChildStdin>,
    },
    /// numbered JPEG, WebP or TIFF pictures
    Still {
        stem: PathBuf,
        digits: usize,
        n: u32,
        written: Vec<PathBuf>,
    },
    /// a PDF's pages so far
    Pdf { pages: PdfPages },
    /// a comic book archive: its zip, the pages written so far and the digits they're
    /// numbered with
    Cbz {
        zip: Box<zip::ZipWriter<BufWriter<File>>>,
        n: u32,
        digits: usize,
    },
}

pub struct Job {
    spec: Spec,
    writer: Writer,
    path: PathBuf,
    sent: u32,
    /// for print: the press the pictures are turned into CMYK for
    print: Option<colour::print::Print>,
}

/// How much lower a background export runs (Unix nice: 0 is normal, 19 the lowest).
pub const BACKGROUND_NICE: i32 = 15;

/// Where ffmpeg is: `KRAYUMI_FFMPEG`, the PATH or a usual folder (one installed on the
/// computer: it may carry encoders the app's own can't, such as x264), or else the one
/// shipped with the app, next to it as `krayumi-ffmpeg` (an LGPL build: see
/// apps/native/packaging/fetch-ffmpeg.sh).
pub fn find_ffmpeg() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("KRAYUMI_FFMPEG").map(PathBuf::from)
        && p.is_file()
    {
        return Some(p);
    }
    system_ffmpeg().or_else(bundled_ffmpeg)
}

/// The FFmpeg shipped beside the app (`krayumi-ffmpeg`), if it's there.
pub fn bundled_ffmpeg() -> Option<PathBuf> {
    let bundled = if cfg!(windows) {
        "krayumi-ffmpeg.exe"
    } else {
        "krayumi-ffmpeg"
    };
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join(bundled)))
        .filter(|p| p.is_file())
}

/// An FFmpeg installed on the computer: the PATH, or a usual folder.
fn system_ffmpeg() -> Option<PathBuf> {
    let exe = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    // (apps opened from the Dock or Start menu don't get the shell's PATH)
    for d in [
        "/opt/homebrew/bin",
        "/usr/local/bin",
        "/usr/bin",
        "C:\\ffmpeg\\bin",
        "C:\\Program Files\\ffmpeg\\bin",
    ] {
        dirs.push(PathBuf::from(d));
    }
    dirs.into_iter().map(|d| d.join(exe)).find(|p| p.is_file())
}

/// ffmpeg's list of encoders (empty when it doesn't run).
fn encoders(ffmpeg: &Path) -> String {
    Command::new(ffmpeg)
        .args(["-hide_banner", "-encoders"])
        .stdin(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

/// The H.264 encoder MP4 goes through: x264 where this FFmpeg has it (a GPL build, such as
/// most installed ones), else Windows' own (Media Foundation, `h264_mf`: the LGPL build the
/// app ships has no x264). None: no MP4 with this FFmpeg.
pub fn h264_encoder(ffmpeg: &Path) -> Option<&'static str> {
    h264_in(&encoders(ffmpeg))
}

fn h264_in(list: &str) -> Option<&'static str> {
    let has = |name: &str| list.split_whitespace().any(|w| w == name);
    ["libx264", "h264_mf"].into_iter().find(|e| has(e))
}

/// What ffmpeg can encode, of the three video formats.
pub fn video_formats(ffmpeg: &Path) -> Vec<Format> {
    formats_in(&encoders(ffmpeg))
}

fn formats_in(list: &str) -> Vec<Format> {
    let has = |name: &str| list.split_whitespace().any(|w| w == name);
    let mut v = Vec::new();
    if h264_in(list).is_some() {
        v.push(Format::Mp4);
    }
    if has("prores_ks") {
        v.push(Format::Prores);
    }
    if has("libvpx-vp9") {
        v.push(Format::Webm);
    }
    v
}

#[cfg(test)]
fn ffmpeg_args(spec: &Spec, out: &Path) -> Vec<String> {
    ffmpeg_args_for(spec, out, "libx264")
}

/// `h264`: the MP4 encoder ([`h264_encoder`]).
fn ffmpeg_args_for(spec: &Spec, out: &Path, h264: &str) -> Vec<String> {
    let mut a: Vec<String> = [
        "-hide_banner",
        "-loglevel",
        "error",
        "-y",
        "-f",
        "rawvideo",
        "-pix_fmt",
        if spec.yuv { "yuv420p" } else { "rgba" },
        "-s",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let (iw, ih) = spec.input.unwrap_or((spec.width, spec.height));
    a.push(format!("{iw}x{ih}"));
    a.extend(["-r".into(), spec.fps.to_string()]);
    if spec.yuv {
        // (the frames are BT.709 already: said so, FFmpeg leaves them as they are)
        a.extend(
            [
                "-colorspace",
                "bt709",
                "-color_range",
                "tv",
                "-color_primaries",
                spec.space.ffmpeg_primaries(),
                "-color_trc",
                "iec61966-2-1",
            ]
            .map(String::from),
        );
    }
    a.extend(["-i".into(), "-".into()]);
    // (the sound is the second input: before any output option, such as the scaling)
    if let Some(wav) = &spec.audio {
        a.extend(["-i".into(), wav.to_string_lossy().into_owned()]);
    }
    if (iw, ih) != (spec.width, spec.height) {
        a.extend([
            "-vf".into(),
            format!("scale={}:{}:flags=lanczos", spec.width, spec.height),
        ]);
    }
    if spec.audio.is_some() {
        a.extend(["-map".into(), "0:v".into(), "-map".into(), "1:a".into()]);
        // (no -shortest: the sound is made as long as the frames, and -shortest holds up to
        // 10 s of frames back to line the streams up, 0.75 GB at 1080p)
        let sound: &[&str] = match spec.format {
            Format::Mp4 => &["-c:a", "aac", "-b:a", "192k"],
            Format::Prores => &["-c:a", "pcm_s16le"],
            _ => &["-c:a", "libopus", "-b:a", "160k"],
        };
        a.extend(sound.iter().map(|s| s.to_string()));
    }
    let mf = spec.format == Format::Mp4 && h264 == "h264_mf";
    let enc: &[&str] = match (spec.format, spec.transparent) {
        // Windows' own H.264 (Media Foundation): by quality, 0–100 (no CRF, preset or tune)
        (Format::Mp4, _) if mf => &[
            "-c:v",
            "h264_mf",
            "-pix_fmt",
            "yuv420p",
            "-rate_control",
            "quality",
            "-quality",
            "{mfq}",
            "-movflags",
            "+faststart",
        ],
        (Format::Mp4, _) => &[
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-crf",
            "{crf}",
            "-preset",
            "slow",
            "-tune",
            "animation",
            "-movflags",
            "+faststart",
        ],
        (Format::Prores, true) => &[
            "-c:v",
            "prores_ks",
            "-profile:v",
            "4444",
            "-pix_fmt",
            "yuva444p10le",
            "-vendor",
            "apl0",
        ],
        (Format::Prores, false) => &[
            "-c:v",
            "prores_ks",
            "-profile:v",
            "4444",
            "-pix_fmt",
            "yuv444p10le",
            "-vendor",
            "apl0",
        ],
        (Format::Webm, true) => &[
            "-c:v",
            "libvpx-vp9",
            "-pix_fmt",
            "yuva420p",
            "-b:v",
            "0",
            "-crf",
            "{crf}",
            "-row-mt",
            "1",
        ],
        (Format::Webm, false) => &[
            "-c:v",
            "libvpx-vp9",
            "-pix_fmt",
            "yuv420p",
            "-b:v",
            "0",
            "-crf",
            "{crf}",
            "-row-mt",
            "1",
        ],
        _ => &[],
    };
    let crf = spec.quality.crf(spec.format);
    // (Media Foundation's quality: higher is better; x264's CRF 16 → 68, 26 → 48)
    let mfq = (100 - 2 * crf as i32).clamp(30, 95).to_string();
    let crf = crf.to_string();
    let lean = spec.lean && spec.format == Format::Mp4 && !mf;
    a.extend(enc.iter().map(|s| match *s {
        "slow" if lean => "medium".to_string(),
        "{mfq}" => mfq.clone(),
        s => s.replace("{crf}", &crf),
    }));
    if lean {
        // past 1080p every reference frame costs tens of MB: one, and none held back (4K:
        // FFmpeg at 0.33 GB instead of 0.57, as fast, files about 40% bigger at the same
        // quality)
        let big = spec.width as u64 * spec.height as u64 > 2 * 1920 * 1080;
        let p = if big {
            "sliced-threads=1:rc-lookahead=0:ref=1:bframes=0"
        } else {
            "sliced-threads=1:rc-lookahead=5:ref=2:bframes=2"
        };
        a.extend(["-x264-params".into(), p.into()]);
    }
    if spec.lean && spec.format == Format::Webm {
        // (all of libvpx's threads weigh on an app drawing at the display's rate: four)
        a.extend(["-lag-in-frames", "0", "-threads", "4"].map(String::from));
    }
    // the pixels' colour space: sRGB (BT.709 primaries are sRGB's) or P3 (SMPTE 432's,
    // with sRGB's tone curve as Apple's P3 video has it); the matrix only carries YUV
    a.extend(
        [
            "-color_primaries",
            spec.space.ffmpeg_primaries(),
            "-color_trc",
            "iec61966-2-1",
            "-colorspace",
            "bt709",
        ]
        .iter()
        .map(|s| s.to_string()),
    );
    for (k, v) in &spec.meta {
        let key = match k.as_str() {
            "Author" => "artist",
            "Software" => "encoder",
            "Copyright" => "copyright",
            "Creation Time" => "creation_time",
            "Title" => "title",
            _ => "comment",
        };
        a.extend(["-metadata".into(), format!("{key}={v}")]);
    }
    a.push(out.to_string_lossy().into_owned());
    a
}

impl Job {
    pub fn begin(spec: Spec) -> Result<Job, String> {
        let mut path = PathBuf::from(&spec.path);
        if !path.is_absolute() {
            return Err("exports go to an absolute path".into());
        }
        if spec.width == 0 || spec.height == 0 || spec.width > 16384 || spec.height > 16384 {
            return Err(format!("a {}×{} export", spec.width, spec.height));
        }
        if spec.fps == 0 || spec.fps > 120 || spec.frames == 0 {
            return Err("nothing to export".into());
        }
        if let Some((iw, ih)) = spec.input
            && (!matches!(spec.format, Format::Mp4 | Format::Prores | Format::Webm)
                || iw == 0
                || ih == 0
                || iw > 16384
                || ih > 16384)
        {
            return Err("only videos are scaled while they're written".into());
        }
        if path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            != Some(spec.format.extension().into())
        {
            path.set_extension(spec.format.extension());
        }
        let file = || -> Result<BufWriter<File>, String> {
            Ok(BufWriter::new(
                File::create(&path).map_err(|e| e.to_string())?,
            ))
        };
        // for print: TIFF and PDF only (the formats printers take)
        let print = match &spec.print {
            Some(ps) if matches!(spec.format, Format::Tiff | Format::Pdf) => {
                Some(ps.make(spec.space)?)
            }
            Some(_) => return Err("only TIFF and PDF are made for print".into()),
            None => None,
        };
        let writer = match spec.format {
            Format::Psd => return Err("a PSD is one frame: psd::write_psd writes it".into()),
            Format::Png => {
                let stem = path.with_extension("");
                let digits = spec.total.max(spec.frames).to_string().len().max(4);
                Writer::Png {
                    stem,
                    digits,
                    n: 0,
                    written: Vec::new(),
                }
            }
            Format::Jpeg | Format::Webp | Format::Tiff | Format::Avif => {
                let stem = path.with_extension("");
                let digits = spec.total.max(spec.frames).to_string().len().max(4);
                Writer::Still {
                    stem,
                    digits,
                    n: 0,
                    written: Vec::new(),
                }
            }
            Format::Pdf => Writer::Pdf {
                pages: match &print {
                    Some(p) => PdfPages::for_print(spec.width, spec.height, p.icc(), &p.name),
                    None => PdfPages::new(spec.width, spec.height, spec.space),
                },
            },
            Format::Cbz => Writer::Cbz {
                zip: Box::new(zip::ZipWriter::new(file()?)),
                n: 0,
                digits: spec.total.max(spec.frames).to_string().len().max(3),
            },
            Format::Gif => {
                let mut enc =
                    gif::Encoder::new(file()?, spec.width as u16, spec.height as u16, &[])
                        .map_err(|e| e.to_string())?;
                enc.set_repeat(if spec.once {
                    gif::Repeat::Finite(0)
                } else {
                    gif::Repeat::Infinite
                })
                .map_err(|e| e.to_string())?;
                if spec.width > 65535 || spec.height > 65535 {
                    return Err("too big for a GIF".into());
                }
                Writer::Gif {
                    enc: Box::new(enc),
                    frames: 0,
                    cs: 0,
                }
            }
            Format::Apng => {
                let mut enc = png::Encoder::new(file()?, spec.width, spec.height);
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                tag_png(&mut enc, &spec.meta, spec.space);
                png_dpi(&mut enc, spec.dpi);
                enc.set_animated(spec.frames, if spec.once { 1 } else { 0 })
                    .map_err(|e| e.to_string())?;
                let w = png_header(enc, spec.space)?;
                Writer::Apng {
                    enc: Box::new(w.into_stream_writer().map_err(|e| e.to_string())?),
                }
            }
            Format::Mp4 | Format::Prores | Format::Webm => {
                let ffmpeg = find_ffmpeg().ok_or("ffmpeg isn't installed")?;
                let h264 = if spec.format == Format::Mp4 {
                    h264_encoder(&ffmpeg).ok_or("this FFmpeg can't write MP4 (no H.264)")?
                } else {
                    "libx264"
                };
                let mut cmd = Command::new(ffmpeg);
                #[cfg(unix)]
                if spec.background {
                    use std::os::unix::process::CommandExt;
                    // SAFETY: setpriority is async-signal-safe; it only lowers this child's
                    // priority (its threads inherit it)
                    unsafe {
                        cmd.pre_exec(|| {
                            libc::setpriority(libc::PRIO_PROCESS, 0, BACKGROUND_NICE);
                            Ok(())
                        });
                    }
                }
                let mut child = cmd
                    .args(ffmpeg_args_for(&spec, &path, h264))
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped())
                    .spawn()
                    .map_err(|e| format!("couldn't start ffmpeg: {e}"))?;
                let stdin = child.stdin.take();
                Writer::Video { child, stdin }
            }
        };
        Ok(Job {
            spec,
            writer,
            path,
            sent: 0,
            print,
        })
    }

    /// Whether this job keeps 16-bit frames (PNG and TIFF pictures, not for print):
    /// give them to [`Job::frame16`]. Others take 8-bit frames (`frame16` rounds them).
    pub fn keeps_16_bits(&self) -> bool {
        self.print.is_none()
            && matches!(self.writer, Writer::Png { .. } | Writer::Still { .. })
            && matches!(self.spec.format, Format::Png | Format::Tiff)
    }

    /// One 16-bit frame (straight RGBA16 as little-endian bytes, width × height), held for
    /// `repeat` output frames: written at 16 bits where the format keeps them, rounded to 8
    /// elsewhere.
    pub fn frame16(&mut self, rgba16: &[u8], repeat: u32) -> Result<(), String> {
        if !self.keeps_16_bits() || self.spec.input.is_some() {
            let eight: Vec<u8> = rgba16
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| ((u16::from_le_bytes(*b) as u32 * 255 + 32767) / 65535) as u8)
                .collect();
            return self.frame(&eight, repeat);
        }
        let (w, h) = (self.spec.width, self.spec.height);
        if rgba16.len() != (w * h * 8) as usize {
            return Err(format!("a frame of {} bytes for {w}×{h}", rgba16.len()));
        }
        if self.sent >= self.spec.frames {
            return Err("more frames than were announced".into());
        }
        self.sent += 1;
        let (bytes, ext) = match self.spec.format {
            Format::Png => (
                png16_bytes(
                    rgba16,
                    w,
                    h,
                    &self.spec.meta,
                    self.spec.space,
                    self.spec.dpi,
                )?,
                "png",
            ),
            _ => (tiff_rgba16(rgba16, w, h, self.spec.space), "tif"),
        };
        let (Writer::Png {
            stem,
            digits,
            n,
            written,
        }
        | Writer::Still {
            stem,
            digits,
            n,
            written,
        }) = &mut self.writer
        else {
            unreachable!("checked above");
        };
        for _ in 0..repeat.max(1) {
            *n += 1;
            let name = format!(
                "{}_{:0width$}.{ext}",
                stem.file_name().unwrap_or_default().to_string_lossy(),
                n,
                width = *digits
            );
            let p = stem.with_file_name(name);
            std::fs::write(&p, &bytes).map_err(|e| e.to_string())?;
            written.push(p);
        }
        Ok(())
    }

    /// One frame (straight RGBA8, width × height), held for `repeat` output frames.
    pub fn frame(&mut self, rgba: &[u8], repeat: u32) -> Result<(), String> {
        let (w, h) = (self.spec.width, self.spec.height);
        let (iw, ih) = self.spec.input.unwrap_or((w, h));
        let video = matches!(self.writer, Writer::Video { .. });
        let want = if self.spec.yuv && video {
            yuv420_len(iw, ih)
        } else {
            (iw * ih * 4) as usize
        };
        if rgba.len() != want {
            return Err(format!("a frame of {} bytes for {iw}×{ih}", rgba.len()));
        }
        if self.sent >= self.spec.frames {
            return Err("more frames than were announced".into());
        }
        self.sent += 1;
        let repeat = repeat.max(1);
        let fps = self.spec.fps as u64;
        // opaque formats: anything see-through goes over white
        let flat;
        let rgba = if (self.spec.transparent && !matches!(self.spec.format, Format::Mp4))
            || (self.spec.yuv && video)
            || rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255)
        {
            rgba
        } else {
            flat = over_white(rgba);
            &flat[..]
        };
        match &mut self.writer {
            Writer::Png {
                stem,
                digits,
                n,
                written,
            } => {
                let mut bytes = Vec::new();
                if let Some(o) = self.spec.one_bit {
                    let (b, bw, bh) = one_bit::bits(rgba, w, h, o.scale);
                    bytes = one_bit::png(&b, bw, bh, o.dpi)?;
                } else {
                    let mut enc = png::Encoder::new(&mut bytes, w, h);
                    enc.set_color(png::ColorType::Rgba);
                    enc.set_depth(png::BitDepth::Eight);
                    enc.set_compression(png::Compression::Fast);
                    tag_png(&mut enc, &self.spec.meta, self.spec.space);
                    png_dpi(&mut enc, self.spec.dpi);
                    let mut wr = png_header(enc, self.spec.space)?;
                    wr.write_image_data(rgba).map_err(|e| e.to_string())?;
                }
                for _ in 0..repeat {
                    *n += 1;
                    let name = format!(
                        "{}_{:0width$}.png",
                        stem.file_name().unwrap_or_default().to_string_lossy(),
                        n,
                        width = *digits
                    );
                    let p = stem.with_file_name(name);
                    std::fs::write(&p, &bytes).map_err(|e| e.to_string())?;
                    written.push(p);
                }
            }
            Writer::Gif { enc, frames, cs } => {
                // GIF delays are in hundredths: spread the rounding over the frames
                *frames += repeat as u64;
                let until = (*frames * 100 + fps / 2) / fps;
                let delay = (until - *cs).clamp(2, 65535);
                *cs += delay;
                let mut px = rgba.to_vec();
                // (a GIF has no colour space: its colours are sRGB's)
                colour::convert_rgba8(&mut px, self.spec.space, Space::Srgb);
                let mut f = gif::Frame::from_rgba_speed(w as u16, h as u16, &mut px, 10);
                f.delay = delay as u16;
                f.dispose = gif::DisposalMethod::Background;
                enc.write_frame(&f).map_err(|e| e.to_string())?;
            }
            Writer::Apng { enc } => {
                enc.set_frame_delay(repeat.min(65535) as u16, self.spec.fps as u16)
                    .map_err(|e| e.to_string())?;
                enc.set_dispose_op(png::DisposeOp::Background)
                    .map_err(|e| e.to_string())?;
                enc.set_blend_op(png::BlendOp::Source)
                    .map_err(|e| e.to_string())?;
                enc.write_all(rgba).map_err(|e| e.to_string())?;
            }
            Writer::Still {
                stem,
                digits,
                n,
                written,
            } => {
                let bytes = match (&self.print, self.spec.one_bit) {
                    (None, Some(o)) if self.spec.format == Format::Tiff => {
                        let (b, bw, bh) = one_bit::bits(rgba, w, h, o.scale);
                        one_bit::tiff(&b, bw, bh, o.dpi)
                    }
                    (Some(p), _) => tiff_cmyk(&p.to_cmyk(rgba), w, h, p.icc()),
                    (None, _) => encode_still(
                        self.spec.format,
                        rgba,
                        w,
                        h,
                        self.spec.quality,
                        self.spec.space,
                    )?,
                };
                let ext = self.spec.format.extension();
                for _ in 0..repeat {
                    *n += 1;
                    let name = format!(
                        "{}_{:0width$}.{ext}",
                        stem.file_name().unwrap_or_default().to_string_lossy(),
                        n,
                        width = *digits
                    );
                    let p = stem.with_file_name(name);
                    std::fs::write(&p, &bytes).map_err(|e| e.to_string())?;
                    written.push(p);
                }
            }
            // (a page a drawing: a held frame is one page)
            Writer::Pdf { pages } => match &self.print {
                Some(p) => pages.add_cmyk(&p.to_cmyk(rgba)),
                None => pages.add(rgba),
            },
            // (a page a drawing, on white paper as a printed comic's: a held frame is one
            // page)
            Writer::Cbz { zip, n, digits } => {
                let page = over_white(rgba);
                let mut bytes = Vec::new();
                {
                    let mut enc = png::Encoder::new(&mut bytes, w, h);
                    enc.set_color(png::ColorType::Rgba);
                    enc.set_depth(png::BitDepth::Eight);
                    enc.set_compression(png::Compression::Fast);
                    tag_png(&mut enc, &self.spec.meta, self.spec.space);
                    png_dpi(&mut enc, self.spec.dpi);
                    let mut wr = png_header(enc, self.spec.space)?;
                    wr.write_image_data(&page).map_err(|e| e.to_string())?;
                    wr.finish().map_err(|e| e.to_string())?;
                }
                *n += 1;
                // (PNG is compressed already: stored as it is)
                let opts = zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored);
                zip.start_file(format!("page_{:0width$}.png", *n, width = *digits), opts)
                    .map_err(|e| e.to_string())?;
                zip.write_all(&bytes).map_err(|e| e.to_string())?;
            }
            Writer::Video { child, stdin } => {
                let pipe = stdin.as_mut().ok_or("ffmpeg stopped")?;
                for _ in 0..repeat {
                    if pipe.write_all(rgba).is_err() {
                        let err = ffmpeg_error(child);
                        return Err(format!("ffmpeg stopped: {err}"));
                    }
                }
            }
        }
        Ok(())
    }

    /// Where it goes (a PNG sequence: its first file's name, before the number).
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Finish the file; returns where it went (a PNG sequence: its first file).
    pub fn end(self) -> Result<String, String> {
        if let Some(wav) = &self.spec.audio {
            // (ffmpeg has read it by the end; it goes either way)
            let wav = wav.clone();
            let r = self.finish();
            let _ = std::fs::remove_file(wav);
            return r;
        }
        self.finish()
    }

    fn finish(self) -> Result<String, String> {
        if self.sent != self.spec.frames {
            return Err(format!("{} of {} frames came", self.sent, self.spec.frames));
        }
        match self.writer {
            Writer::Png { written, .. } | Writer::Still { written, .. } => Ok(written
                .first()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default()),
            Writer::Pdf { pages } => {
                std::fs::write(&self.path, pages.finish(&self.spec.meta))
                    .map_err(|e| e.to_string())?;
                Ok(self.path.to_string_lossy().into_owned())
            }
            Writer::Cbz { zip, .. } => {
                let mut f = zip.finish().map_err(|e| e.to_string())?;
                f.flush().map_err(|e| e.to_string())?;
                Ok(self.path.to_string_lossy().into_owned())
            }
            Writer::Gif { enc, .. } => {
                enc.into_inner()
                    .map_err(|e| e.to_string())?
                    .flush()
                    .map_err(|e| e.to_string())?;
                Ok(self.path.to_string_lossy().into_owned())
            }
            Writer::Apng { enc } => {
                enc.finish().map_err(|e| e.to_string())?;
                Ok(self.path.to_string_lossy().into_owned())
            }
            Writer::Video {
                mut child,
                mut stdin,
            } => {
                drop(stdin.take());
                let status = child.wait().map_err(|e| e.to_string())?;
                if !status.success() {
                    return Err(format!("ffmpeg failed: {}", ffmpeg_error(&mut child)));
                }
                Ok(self.path.to_string_lossy().into_owned())
            }
        }
    }

    /// Stop, and take away what was written.
    pub fn cancel(self) {
        if let Some(wav) = &self.spec.audio {
            let _ = std::fs::remove_file(wav);
        }
        match self.writer {
            Writer::Png { written, .. } | Writer::Still { written, .. } => {
                for p in written {
                    let _ = std::fs::remove_file(p);
                }
            }
            // (nothing written until the end)
            Writer::Pdf { .. } => {}
            Writer::Cbz { zip, .. } => {
                drop(zip);
                let _ = std::fs::remove_file(&self.path);
            }
            Writer::Video { mut child, stdin } => {
                drop(stdin);
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(&self.path);
            }
            Writer::Gif { enc, .. } => {
                drop(enc);
                let _ = std::fs::remove_file(&self.path);
            }
            Writer::Apng { enc } => {
                drop(enc);
                let _ = std::fs::remove_file(&self.path);
            }
        }
    }
}

fn ffmpeg_error(child: &mut Child) -> String {
    use std::io::Read;
    let mut s = String::new();
    if let Some(mut e) = child.stderr.take() {
        let _ = e.read_to_string(&mut s);
    }
    s.lines().last().unwrap_or("it stopped").trim().to_string()
}

/// Bytes of a `w` × `h` YUV 4:2:0 frame (chroma rounded up on odd sides).
pub fn yuv420_len(w: u32, h: u32) -> usize {
    let (w, h) = (w as usize, h as usize);
    w * h + 2 * w.div_ceil(2) * h.div_ceil(2)
}

/// Rows `2·pair` and `2·pair + 1` of straight RGBA8 (`w` wide, `h` tall; see-through goes
/// over white) as YUV 4:2:0, BT.709 limited range: their two luma rows and their one row of
/// each chroma. A frame is all its row pairs (on many threads at once, say), laid out as
/// [`rgba_to_yuv420`] does.
pub fn yuv420_row_pair(
    rgba: &[u8],
    w: u32,
    h: u32,
    pair: usize,
    y: &mut [u8],
    u: &mut [u8],
    v: &mut [u8],
) {
    let (w, h) = (w as usize, h as usize);
    let (kr, kb) = (0.2126f32, 0.0722f32);
    let kg = 1.0 - kr - kb;
    let rows = (2 * pair..(2 * pair + 2).min(h)).collect::<Vec<_>>();
    let px = |x: usize, row: usize| {
        let p = &rgba[(row * w + x) * 4..][..4];
        let a = p[3] as f32 / 255.0;
        let c = |i: usize| (p[i] as f32 * a + 255.0 * (1.0 - a)) / 255.0;
        (c(0), c(1), c(2))
    };
    for (k, &row) in rows.iter().enumerate() {
        for x in 0..w {
            let (r, g, b) = px(x, row);
            let l = kr * r + kg * g + kb * b;
            y[k * w + x] = (16.0 + 219.0 * l).round().clamp(0.0, 255.0) as u8;
        }
    }
    for cx in 0..w.div_ceil(2) {
        let (mut cb, mut cr, mut n) = (0.0f32, 0.0f32, 0.0f32);
        for &row in &rows {
            for x in (2 * cx)..(2 * cx + 2).min(w) {
                let (r, g, b) = px(x, row);
                let l = kr * r + kg * g + kb * b;
                cb += (b - l) / (2.0 * (1.0 - kb));
                cr += (r - l) / (2.0 * (1.0 - kr));
                n += 1.0;
            }
        }
        u[cx] = (128.0 + 224.0 * cb / n).round().clamp(0.0, 255.0) as u8;
        v[cx] = (128.0 + 224.0 * cr / n).round().clamp(0.0, 255.0) as u8;
    }
}

/// Straight RGBA8 as one YUV 4:2:0 frame (all of Y, then U, then V), BT.709 limited range,
/// for a video's [`Spec::yuv`].
pub fn rgba_to_yuv420(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let (wu, hu) = (w as usize, h as usize);
    let (cw, ch) = (wu.div_ceil(2), hu.div_ceil(2));
    let mut out = vec![0u8; yuv420_len(w, h)];
    let (ys, uv) = out.split_at_mut(wu * hu);
    let (us, vs) = uv.split_at_mut(cw * ch);
    for pair in 0..ch {
        let y0 = 2 * pair * wu;
        let y1 = ((2 * pair + 2).min(hu)) * wu;
        yuv420_row_pair(
            rgba,
            w,
            h,
            pair,
            &mut ys[y0..y1],
            &mut us[pair * cw..(pair + 1) * cw],
            &mut vs[pair * cw..(pair + 1) * cw],
        );
    }
    out
}

/// Straight RGBA over white, opaque (for formats without transparency).
fn over_white(rgba: &[u8]) -> Vec<u8> {
    let mut out = rgba.to_vec();
    for px in out.as_chunks_mut::<4>().0 {
        let a = px[3] as u32;
        if a == 255 {
            continue;
        }
        for v in &mut px[..3] {
            *v = ((*v as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
        }
        px[3] = 255;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn spec(format: Format, dir: &Path, name: &str, frames: u32) -> Spec {
        Spec {
            format,
            path: dir.join(name).to_string_lossy().into_owned(),
            width: 8,
            height: 6,
            input: None,
            fps: 12,
            transparent: true,
            frames,
            total: 0,
            once: false,
            audio: None,
            quality: Quality::Best,
            meta: Vec::new(),
            dpi: None,
            lean: false,
            yuv: false,
            background: false,
            space: Space::Srgb,
            print: None,
            one_bit: None,
        }
    }

    pub(super) fn frame(r: u8, a: u8) -> Vec<u8> {
        [r, 0, 0, a].repeat(8 * 6)
    }

    fn tmp() -> PathBuf {
        // (a count too: on Windows the clock can give two tests running at once the same time)
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!(
            "pp-export-{}-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn png_sequences_number_every_frame() {
        let d = tmp();
        let mut j = Job::begin(spec(Format::Png, &d, "walk.png", 2)).unwrap();
        j.frame(&frame(255, 255), 2).unwrap();
        j.frame(&frame(10, 0), 1).unwrap();
        let first = j.end().unwrap();
        assert!(first.ends_with("walk_0001.png"), "{first}");
        let mut names: Vec<_> = std::fs::read_dir(&d)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["walk_0001.png", "walk_0002.png", "walk_0003.png"]);
        // the last one kept its transparency
        let dec = png::Decoder::new(std::io::BufReader::new(
            File::open(d.join("walk_0003.png")).unwrap(),
        ));
        let mut r = dec.read_info().unwrap();
        let mut buf = vec![0; r.output_buffer_size().unwrap()];
        r.next_frame(&mut buf).unwrap();
        assert_eq!(buf[3], 0);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn pngs_say_srgb_and_carry_the_credits() {
        let d = tmp();
        let mut s = spec(Format::Png, &d, "walk.png", 1);
        s.meta = vec![
            ("Software".into(), "Krayumi".into()),
            ("Author".into(), "Zoë".into()),
            ("Credits".into(), "Drawn with Ana and 李".into()),
        ];
        let mut j = Job::begin(s).unwrap();
        j.frame(&frame(255, 255), 1).unwrap();
        let p = j.end().unwrap();
        let r = png::Decoder::new(std::io::BufReader::new(File::open(&p).unwrap()))
            .read_info()
            .unwrap();
        let info = r.info();
        assert!(info.srgb.is_some(), "an sRGB chunk");
        let text: Vec<_> = info
            .uncompressed_latin1_text
            .iter()
            .map(|t| (t.keyword.as_str(), t.text.as_str()))
            .collect();
        assert_eq!(
            text,
            [
                ("Software", "Krayumi"),
                ("Author", "Zoë"),
                // (PNG text is Latin-1)
                ("Credits", "Drawn with Ana and ?")
            ]
        );
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn mp4_goes_through_x264_or_windows_own_h264() {
        // a GPL FFmpeg (x264), the app's LGPL one on Windows (Media Foundation), on Linux
        // (no H.264 of either: WebM and ProRes only)
        let gpl = " V....D libx264  libx264 H.264\n V....D h264_mf  H264 via MediaFoundation\n V..... prores_ks\n V....D libvpx-vp9 ";
        let win = " V....D libopenh264 \n V....D h264_mf  H264 via MediaFoundation\n V..... prores_ks\n V....D libvpx-vp9 ";
        let lin =
            " V....D libopenh264 \n V....D h264_vaapi \n V..... prores_ks\n V....D libvpx-vp9 ";
        assert_eq!(h264_in(gpl), Some("libx264"));
        assert_eq!(h264_in(win), Some("h264_mf"));
        assert_eq!(h264_in(lin), None);
        assert_eq!(
            formats_in(win),
            vec![Format::Mp4, Format::Prores, Format::Webm]
        );
        assert_eq!(formats_in(lin), vec![Format::Prores, Format::Webm]);
        let d = tmp();
        let mut s = spec(Format::Mp4, &d, "a.mp4", 1);
        s.lean = true;
        let a = ffmpeg_args_for(&s, Path::new("/x/a.mp4"), "h264_mf").join(" ");
        assert!(a.contains("-c:v h264_mf -pix_fmt yuv420p -rate_control quality -quality 68"));
        assert!(!a.contains("libx264") && !a.contains("-crf") && !a.contains("x264-params"));
        assert!(a.contains("-movflags +faststart"));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn videos_get_their_quality_colour_tags_and_metadata() {
        let d = tmp();
        let mut s = spec(Format::Mp4, &d, "a.mp4", 1);
        let args = |s: &Spec| ffmpeg_args(s, Path::new("/x/a.mp4")).join(" ");
        assert!(args(&s).contains("-crf 16"));
        assert!(args(&s).contains("-color_primaries bt709 -color_trc iec61966-2-1"));
        assert!(!args(&s).contains("-metadata"));
        s.quality = Quality::Small;
        s.meta = vec![("Author".into(), "Ana".into())];
        assert!(args(&s).contains("-crf 26"));
        assert!(args(&s).contains("-metadata artist=Ana"));
        assert!(!args(&s).contains("x264-params"));
        s.lean = true;
        assert!(args(&s).contains("-x264-params sliced-threads=1:rc-lookahead=5:ref=2:bframes=2"));
        assert!(args(&s).contains("-preset medium"));
        (s.width, s.height) = (3840, 2160);
        assert!(args(&s).contains("-x264-params sliced-threads=1:rc-lookahead=0:ref=1:bframes=0"));
        (s.width, s.height) = (8, 6);
        s.format = Format::Webm;
        s.quality = Quality::Good;
        assert!(args(&s).contains("-crf 33"));
        assert!(!args(&s).contains("x264-params"), "x264's only");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn gifs_and_apngs_hold_frames_by_time() {
        let d = tmp();
        // 12 fps: held 2 frames = 1/6 s ≈ 17 hundredths (rounding spread out)
        let mut g = Job::begin(spec(Format::Gif, &d, "a.gif", 2)).unwrap();
        g.frame(&frame(255, 255), 2).unwrap();
        g.frame(&frame(0, 0), 1).unwrap();
        let p = g.end().unwrap();
        let mut opts = gif::DecodeOptions::new();
        opts.set_color_output(gif::ColorOutput::RGBA);
        let mut dec = opts.read_info(File::open(&p).unwrap()).unwrap();
        let mut delays = Vec::new();
        while let Some(f) = dec.read_next_frame().unwrap() {
            delays.push(f.delay);
        }
        assert_eq!(delays, [17, 8]);

        let mut a = Job::begin(spec(Format::Apng, &d, "a.png", 2)).unwrap();
        a.frame(&frame(255, 255), 3).unwrap();
        a.frame(&frame(0, 128), 1).unwrap();
        let p = a.end().unwrap();
        let dec = png::Decoder::new(std::io::BufReader::new(File::open(&p).unwrap()));
        let r = dec.read_info().unwrap();
        let ctl = r.info().animation_control.unwrap();
        assert_eq!(ctl.num_frames, 2);
        // announced frames must all come
        let mut short = Job::begin(spec(Format::Gif, &d, "b.gif", 3)).unwrap();
        short.frame(&frame(1, 255), 1).unwrap();
        assert!(short.end().is_err());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn videos_go_through_ffmpeg_when_it_is_there() {
        let Some(ff) = find_ffmpeg() else {
            return; // (not installed here)
        };
        let formats = video_formats(&ff);
        let d = tmp();
        // a second of silence-ish sound to go with them
        let wav = d.join("sound.wav");
        let mut w = Vec::new();
        let n: u32 = 48000;
        for (tag, v) in [(b"RIFF", 36 + n * 4), (b"WAVE", 0)] {
            w.extend_from_slice(tag);
            if tag == b"RIFF" {
                w.extend_from_slice(&v.to_le_bytes());
            }
        }
        w.extend_from_slice(b"fmt ");
        w.extend_from_slice(&16u32.to_le_bytes());
        for v in [1u16, 2] {
            w.extend_from_slice(&v.to_le_bytes());
        }
        for v in [48000u32, 48000 * 4] {
            w.extend_from_slice(&v.to_le_bytes());
        }
        for v in [4u16, 16] {
            w.extend_from_slice(&v.to_le_bytes());
        }
        w.extend_from_slice(b"data");
        w.extend_from_slice(&(n * 4).to_le_bytes());
        w.extend(std::iter::repeat_n(0u8, (n * 4) as usize));
        for f in formats {
            std::fs::write(&wav, &w).unwrap();
            let mut s = spec(f, &d, "clip", 2);
            s.audio = Some(wav.clone());
            s.width = 16;
            s.height = 16;
            s.transparent = f != Format::Mp4;
            let mut j = Job::begin(s).unwrap();
            j.frame(&[200, 10, 10, 255].repeat(256), 3).unwrap();
            j.frame(&[10, 10, 200, 128].repeat(256), 2).unwrap();
            let p = j.end().unwrap();
            assert!(p.ends_with(f.extension()), "{p}");
            assert!(std::fs::metadata(&p).unwrap().len() > 100, "{p}");
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn videos_are_scaled_from_the_size_frames_come_at() {
        let mut s = spec(Format::Mp4, Path::new("/x"), "a.mp4", 1);
        s.input = Some((16, 12));
        let a = ffmpeg_args(&s, Path::new("/x/a.mp4")).join(" ");
        assert!(
            a.contains("-s 16x12") && a.contains("-vf scale=8:6:flags=lanczos"),
            "{a}"
        );
        // only videos
        s.format = Format::Png;
        assert!(Job::begin(s).is_err());
        let Some(ff) = find_ffmpeg() else { return };
        if !video_formats(&ff).contains(&Format::Mp4) {
            return;
        }
        let d = tmp();
        let mut s = spec(Format::Mp4, &d, "half.mp4", 1);
        (s.width, s.height, s.input) = (16, 8, Some((32, 16)));
        let mut j = Job::begin(s).unwrap();
        // a wrong size is refused; the right one goes
        assert!(j.frame(&[0, 0, 0, 255].repeat(16 * 8), 1).is_err());
        j.frame(&[0, 0, 0, 255].repeat(32 * 16), 1).unwrap();
        let p = j.end().unwrap();
        let probe = ff.with_file_name("ffprobe");
        if let Ok(out) = Command::new(probe)
            .args(["-v", "error", "-select_streams", "v:0", "-show_entries"])
            .args(["stream=width,height", "-of", "csv=p=0", &p])
            .output()
        {
            assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "16,8");
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    /// A video scaled while it's written keeps its sound (the sound goes in as FFmpeg's
    /// second input, before the scaling: an output option).
    #[test]
    fn scaled_videos_keep_their_sound() {
        let mut s = spec(Format::Mp4, Path::new("/x"), "a.mp4", 1);
        s.input = Some((16, 12));
        s.audio = Some(PathBuf::from("/x/s.wav"));
        let a = ffmpeg_args(&s, Path::new("/x/a.mp4"));
        let at = |k: &str| a.iter().position(|x| x == k).unwrap();
        assert!(at("/x/s.wav") < at("-vf"), "{a:?}");
        let Some(ff) = find_ffmpeg() else { return };
        if !video_formats(&ff).contains(&Format::Mp4) {
            return;
        }
        let d = tmp();
        let wav = d.join("s.wav");
        let mut w = Vec::new();
        for (tag, v) in [(b"RIFF", 36 + 24000 * 4u32), (b"WAVE", 0)] {
            w.extend_from_slice(tag);
            if tag == b"RIFF" {
                w.extend_from_slice(&v.to_le_bytes());
            }
        }
        w.extend_from_slice(b"fmt ");
        w.extend_from_slice(&16u32.to_le_bytes());
        for v in [1u16, 2] {
            w.extend_from_slice(&v.to_le_bytes());
        }
        for v in [48000u32, 48000 * 4] {
            w.extend_from_slice(&v.to_le_bytes());
        }
        for v in [4u16, 16] {
            w.extend_from_slice(&v.to_le_bytes());
        }
        w.extend_from_slice(b"data");
        w.extend_from_slice(&(24000u32 * 4).to_le_bytes());
        w.extend(
            (0..24000 * 2).flat_map(|i: i32| (((i / 2) % 100 - 50) as i16 * 300).to_le_bytes()),
        );
        std::fs::write(&wav, &w).unwrap();
        let mut s = spec(Format::Mp4, &d, "half.mp4", 1);
        (s.width, s.height, s.input, s.audio) = (16, 8, Some((32, 16)), Some(wav.clone()));
        let mut j = Job::begin(s).unwrap();
        j.frame(&[0, 0, 0, 255].repeat(32 * 16), 6).unwrap();
        let p = j.end().unwrap();
        assert!(!wav.exists(), "the sound file goes once it's in");
        if let Ok(out) = Command::new(ff.with_file_name("ffprobe"))
            .args(["-v", "error", "-select_streams", "a:0", "-show_entries"])
            .args(["stream=codec_name", "-of", "csv=p=0", &p])
            .output()
        {
            assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "aac");
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    /// YUV frames: BT.709's colours, and FFmpeg reads them back to the same picture.
    #[test]
    fn yuv_frames_are_bt709_and_go_through_ffmpeg() {
        // white, black, and pure red (BT.709 limited: Y 63, Cb 102, Cr 240)
        let px = [
            [255, 255, 255, 255],
            [0, 0, 0, 255],
            [255, 0, 0, 255],
            [0, 0, 0, 0],
        ];
        for (p, want) in px.iter().zip([
            [235, 128, 128],
            [16, 128, 128],
            [63, 102, 240],
            [235, 128, 128],
        ]) {
            let f = rgba_to_yuv420(&p.repeat(4), 2, 2);
            assert_eq!(f.len(), 6);
            assert_eq!([f[0], f[4], f[5]], want, "{p:?}");
        }
        // odd sides: chroma rounded up
        assert_eq!(rgba_to_yuv420(&[9; 3 * 3 * 4], 3, 3).len(), 9 + 2 * 4);
        let Some(ff) = find_ffmpeg() else { return };
        if !video_formats(&ff).contains(&Format::Mp4) {
            return;
        }
        let d = tmp();
        let mut s = spec(Format::Mp4, &d, "y.mp4", 1);
        (s.width, s.height, s.yuv, s.lean) = (32, 16, true, true);
        // four flat colours (H.264's loss on flat areas is small)
        let mut rgba = Vec::new();
        for y in 0..16 {
            for x in 0..32 {
                rgba.extend(match (x < 16, y < 8) {
                    (true, true) => [232, 73, 47, 255],
                    (false, true) => [90, 150, 210, 255],
                    (true, false) => [246, 244, 239, 255],
                    (false, false) => [22, 22, 26, 255],
                });
            }
        }
        let mut j = Job::begin(s).unwrap();
        assert!(j.frame(&rgba, 1).is_err(), "RGBA isn't taken");
        j.frame(&rgba_to_yuv420(&rgba, 32, 16), 1).unwrap();
        let p = j.end().unwrap();
        let out = Command::new(&ff)
            .args([
                "-v", "error", "-i", &p, "-f", "rawvideo", "-pix_fmt", "rgba", "-",
            ])
            .output()
            .unwrap();
        assert_eq!(out.stdout.len(), rgba.len());
        // each colour's middle (its edges ring a little)
        let worst = [(4, 3), (27, 3), (4, 12), (27, 12)]
            .iter()
            .flat_map(|&(x, y)| (0..3).map(move |c| (y * 32 + x) * 4 + c))
            .map(|i| (out.stdout[i] as i32 - rgba[i] as i32).abs())
            .max()
            .unwrap();
        assert!(worst <= 6, "decoded back within {worst}");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn see_through_pixels_go_over_white_when_flattened() {
        assert_eq!(over_white(&[0, 0, 0, 0]), [255, 255, 255, 255]);
        assert_eq!(over_white(&[0, 0, 0, 255]), [0, 0, 0, 255]);
        assert_eq!(over_white(&[0, 0, 0, 128])[0], 127);
    }
}

#[cfg(test)]
mod still_tests {
    use super::*;

    /// A 40 × 30 picture: a red half and a see-through half.
    fn picture() -> Vec<u8> {
        (0..40 * 30)
            .flat_map(|i| {
                if i % 40 < 20 {
                    [200, 20, 20, 255]
                } else {
                    [0, 0, 255, 0]
                }
            })
            .collect()
    }

    #[test]
    fn jpeg_webp_and_tiff_read_back() {
        let px = picture();
        let jpg = encode_still(Format::Jpeg, &px, 40, 30, Quality::Best, Space::Srgb).unwrap();
        assert_eq!(&jpg[..2], &[0xFF, 0xD8]);
        let webp = encode_still(Format::Webp, &px, 40, 30, Quality::Best, Space::Srgb).unwrap();
        assert_eq!(&webp[..4], b"RIFF");
        assert_eq!(&webp[8..12], b"WEBP");
        let tif = encode_still(Format::Tiff, &px, 40, 30, Quality::Best, Space::Srgb).unwrap();
        assert_eq!(&tif[..4], b"II*\0");
        // the pixels at the end, as given
        assert_eq!(&tif[tif.len() - px.len()..], &px[..]);
        assert!(encode_still(Format::Png, &px, 40, 30, Quality::Best, Space::Srgb).is_err());
        assert!(encode_still(Format::Jpeg, &px[..8], 40, 30, Quality::Best, Space::Srgb).is_err());
        // smaller files at lower quality
        let small = encode_still(Format::Jpeg, &px, 40, 30, Quality::Small, Space::Srgb).unwrap();
        assert!(small.len() <= jpg.len());
    }

    #[test]
    fn a_pdf_has_a_page_a_picture() {
        let mut pdf = PdfPages::new(40, 30, Space::Srgb);
        pdf.add(&picture());
        pdf.add(&vec![255; 40 * 30 * 4]);
        assert_eq!(pdf.len(), 2);
        let bytes = pdf.finish(&[("Author".into(), "Ana (me)".into())]);
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.starts_with("%PDF-1.4"));
        assert!(text.contains("/Count 2"));
        assert!(text.contains("/MediaBox [0 0 30.00 22.50]"));
        // (UTF-16: "Ana (me)" with its byte-order mark)
        assert!(text.contains("/Author <FEFF0041006E006100200028006D00650029>"));
        // the first page has a soft mask (see-through), the second doesn't
        assert_eq!(text.matches("/SMask").count(), 1);
        // every object the cross-reference names starts where it says (in bytes)
        let find = |needle: &[u8]| bytes.windows(needle.len()).rposition(|w| w == needle);
        // ("\nxref": not the "xref" in "startxref")
        let xref = find(b"\nxref\n").unwrap() + 1;
        let sx = find(b"startxref\n").unwrap() + 10;
        let start: usize = String::from_utf8_lossy(&bytes[sx..])
            .lines()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(start, xref);
        let table = String::from_utf8_lossy(&bytes[xref..]).into_owned();
        for (i, line) in table.lines().skip(3).take(11).enumerate() {
            let at: usize = line[..10].parse().unwrap();
            assert!(
                bytes[at..].starts_with(format!("{} 0 obj", i + 1).as_bytes()),
                "object {}",
                i + 1
            );
        }
    }

    /// Every file a P3 project writes carries the Display P3 profile, and sRGB ones don't
    /// change.
    #[test]
    fn p3_pictures_carry_their_profile() {
        let px = picture();
        let p3 = Space::DisplayP3.icc();
        let has = |bytes: &[u8], needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
        // JPEG: an APP2 ICC_PROFILE segment, read back by the decoder
        let jpg = encode_still(Format::Jpeg, &px, 40, 30, Quality::Best, Space::DisplayP3).unwrap();
        let mut dec = image::codecs::jpeg::JpegDecoder::new(std::io::Cursor::new(&jpg)).unwrap();
        use image::ImageDecoder;
        assert_eq!(dec.icc_profile().unwrap().as_deref(), Some(p3));
        let plain = encode_still(Format::Jpeg, &px, 40, 30, Quality::Best, Space::Srgb).unwrap();
        assert!(!has(&plain, b"ICC_PROFILE"));
        // WebP: an ICCP chunk
        let webp =
            encode_still(Format::Webp, &px, 40, 30, Quality::Best, Space::DisplayP3).unwrap();
        assert!(has(&webp, b"ICCP") && has(&webp, p3));
        // TIFF: tag 34675, and the pixels still at the end
        let tif = encode_still(Format::Tiff, &px, 40, 30, Quality::Best, Space::DisplayP3).unwrap();
        assert!(has(&tif, &34675u16.to_le_bytes()) && has(&tif, p3));
        assert_eq!(&tif[tif.len() - px.len()..], &px[..]);
        let at = tif.len() - px.len();
        assert_eq!(at % 4, 0);
        // PDF: the pictures in an ICC-based space, its profile a stream of 3 components
        let mut pdf = PdfPages::new(40, 30, Space::DisplayP3);
        pdf.add(&px);
        let bytes = pdf.finish(&[]);
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("/ColorSpace [/ICCBased 8 0 R]"), "{text}");
        assert!(text.contains("8 0 obj\n<< /N 3 /Alternate /DeviceRGB"));
        let mut plain = PdfPages::new(40, 30, Space::Srgb);
        plain.add(&px);
        assert!(!String::from_utf8_lossy(&plain.finish(&[])).contains("ICCBased"));
    }

    #[test]
    fn p3_pngs_say_so_and_read_back() {
        let dir = std::env::temp_dir().join(format!("krayumi-p3png-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("p3.png");
        let px = super::tests::frame(250, 255);
        write_png(&path, &px, 8, 6, &[], Space::DisplayP3).unwrap();
        let dec = png::Decoder::new(std::io::BufReader::new(File::open(&path).unwrap()));
        let r = dec.read_info().unwrap();
        let info = r.info();
        assert!(info.srgb.is_none());
        assert_eq!(info.icc_profile.as_deref(), Some(Space::DisplayP3.icc()));
        let c = info.coding_independent_code_points.unwrap();
        assert_eq!((c.color_primaries, c.transfer_function), (12, 13));
        // and an sRGB project's is as before: an sRGB chunk, no profile
        write_png(&path, &px, 8, 6, &[], Space::Srgb).unwrap();
        let dec = png::Decoder::new(std::io::BufReader::new(File::open(&path).unwrap()));
        let r = dec.read_info().unwrap();
        assert!(r.info().srgb.is_some() && r.info().icc_profile.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn p3_gifs_are_turned_into_srgb_and_videos_tagged_p3() {
        let dir = std::env::temp_dir().join(format!("krayumi-p3gif-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = super::tests::spec(Format::Gif, &dir, "a.gif", 1);
        s.space = Space::DisplayP3;
        s.transparent = false;
        let mut job = Job::begin(s).unwrap();
        // P3's own red is outside sRGB: clipped to sRGB's red, not shown as P3 numbers
        let red = [255, 0, 0, 255].repeat(8 * 6);
        job.frame(&red, 1).unwrap();
        let out = job.end().unwrap();
        let mut opts = gif::DecodeOptions::new();
        opts.set_color_output(gif::ColorOutput::RGBA);
        let mut dec = opts.read_info(File::open(&out).unwrap()).unwrap();
        let f = dec.read_next_frame().unwrap().unwrap();
        assert_eq!(&f.buffer[..4], &[255, 0, 0, 255]);
        // a P3 green isn't kept as its numbers
        let mut s = super::tests::spec(Format::Gif, &dir, "b.gif", 1);
        s.space = Space::DisplayP3;
        let mut job = Job::begin(s).unwrap();
        job.frame(&[128, 200, 64, 255].repeat(8 * 6), 1).unwrap();
        let out = job.end().unwrap();
        let mut opts = gif::DecodeOptions::new();
        opts.set_color_output(gif::ColorOutput::RGBA);
        let mut dec = opts.read_info(File::open(&out).unwrap()).unwrap();
        let f = dec.read_next_frame().unwrap().unwrap();
        let want = colour::Converter::new(Space::DisplayP3, Space::Srgb).rgb8([128, 200, 64]);
        for i in 0..3 {
            assert!(
                (f.buffer[i] as i32 - want[i] as i32).abs() <= 4,
                "{:?} {want:?}",
                &f.buffer[..3]
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
        // videos: P3 primaries, sRGB's curve
        let mut s = super::tests::spec(Format::Mp4, &dir, "a.mp4", 1);
        s.space = Space::DisplayP3;
        let a = ffmpeg_args(&s, Path::new("/x/a.mp4")).join(" ");
        assert!(
            a.contains("-color_primaries smpte432 -color_trc iec61966-2-1"),
            "{a}"
        );
        assert!(!a.contains("-color_primaries bt709"), "{a}");
    }
}

#[cfg(test)]
mod job_still_tests {
    use super::*;

    fn spec(format: Format, path: &Path, frames: u32) -> Spec {
        Spec {
            format,
            path: path.to_string_lossy().into_owned(),
            width: 8,
            height: 6,
            input: None,
            fps: 12,
            transparent: true,
            frames,
            total: frames,
            once: false,
            audio: None,
            quality: Quality::Good,
            meta: Vec::new(),
            dpi: None,
            lean: false,
            yuv: false,
            background: false,
            space: Space::Srgb,
            print: None,
            one_bit: None,
        }
    }

    /// a TIFF's tag values (little-endian, one directory): tag → (type, count, value)
    fn tiff_tags(b: &[u8]) -> std::collections::HashMap<u16, (u16, u32, u32)> {
        let u16_at = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
        let u32_at = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        let ifd = u32_at(4) as usize;
        (0..u16_at(ifd) as usize)
            .map(|k| {
                let e = ifd + 2 + k * 12;
                (u16_at(e), (u16_at(e + 2), u32_at(e + 4), u32_at(e + 8)))
            })
            .collect()
    }

    #[test]
    fn sixteen_bit_frames_stay_16_bit_in_png_and_tiff() {
        let dir = std::env::temp_dir().join(format!("krayumi-16-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // 8 × 6, a ramp of values 8 bits can't tell apart
        let px: Vec<u8> = (0..8 * 6u16)
            .flat_map(|i| [1000 + i, 2000, 3000, 65535])
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let mut job = Job::begin(spec(Format::Png, &dir.join("deep.png"), 1)).unwrap();
        assert!(job.keeps_16_bits());
        job.frame16(&px, 1).unwrap();
        let out = job.end().unwrap();
        let dec = png::Decoder::new(std::io::BufReader::new(File::open(&out).unwrap()));
        let mut r = dec.read_info().unwrap();
        assert_eq!(r.info().bit_depth, png::BitDepth::Sixteen);
        let mut buf = vec![0u8; r.output_buffer_size().unwrap()];
        r.next_frame(&mut buf).unwrap();
        let first = u16::from_be_bytes([buf[0], buf[1]]);
        let second = u16::from_be_bytes([buf[8], buf[9]]);
        assert_eq!((first, second), (1000, 1001));
        // TIFF: 16 bits a sample, the pixels as given
        let mut job = Job::begin(spec(Format::Tiff, &dir.join("deep.tif"), 1)).unwrap();
        job.frame16(&px, 1).unwrap();
        let tif = std::fs::read(job.end().unwrap()).unwrap();
        let t = tiff_tags(&tif);
        let bits_at = t[&258].2 as usize;
        assert_eq!(u16::from_le_bytes([tif[bits_at], tif[bits_at + 1]]), 16);
        assert_eq!(&tif[tif.len() - px.len()..], &px[..]);
        // a GIF takes it rounded to 8 bits
        let mut s = spec(Format::Gif, &dir.join("x.gif"), 1);
        s.transparent = false;
        let mut job = Job::begin(s).unwrap();
        assert!(!job.keeps_16_bits());
        job.frame16(&px, 1).unwrap();
        job.end().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn print_exports_are_cmyk_for_the_press() {
        let dir = std::env::temp_dir().join(format!("krayumi-cmyk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // red, and transparent (paper)
        let px: Vec<u8> = (0..8 * 6)
            .flat_map(|i| {
                if i < 24 {
                    [255, 0, 0, 255]
                } else {
                    [0, 0, 0, 0]
                }
            })
            .collect();
        let print = || PrintSpec {
            press: "fogra39".into(),
            profile: None,
            relative: false,
        };
        // TIFF: separated, four inks, the press's profile, red as magenta and yellow
        let mut s = spec(Format::Tiff, &dir.join("print.tif"), 1);
        s.print = Some(print());
        let mut job = Job::begin(s).unwrap();
        job.frame(&px, 1).unwrap();
        let out = job.end().unwrap();
        let tif = std::fs::read(&out).unwrap();
        let t = tiff_tags(&tif);
        assert_eq!(t[&262].2, 5);
        assert_eq!(t[&277].2, 4);
        assert_eq!(t[&332].2, 1);
        assert!(!t.contains_key(&338));
        let icc = colour::print::Press::Fogra39.icc();
        let (_, n, at) = t[&34675];
        assert_eq!(&tif[at as usize..at as usize + n as usize], icc);
        let data = &tif[t[&273].2 as usize..];
        assert!(
            data[1] > 180 && data[2] > 180 && data[0] < 40,
            "{:?}",
            &data[..4]
        );
        let paper = &data[(8 * 6 - 1) * 4..][..4];
        assert!(paper.iter().all(|&v| v <= 3), "{paper:?}");
        // PDF: CMYK pages with the press as its output intent
        let mut s = spec(Format::Pdf, &dir.join("print.pdf"), 1);
        s.print = Some(print());
        let mut job = Job::begin(s).unwrap();
        job.frame(&px, 1).unwrap();
        let out = job.end().unwrap();
        let pdf = std::fs::read(&out).unwrap();
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/OutputIntents [<< /Type /OutputIntent /S /GTS_PDFX"));
        assert!(text.contains("/DestOutputProfile 8 0 R"));
        assert!(text.contains("/ColorSpace [/ICCBased 8 0 R]"));
        assert!(text.contains("8 0 obj\n<< /N 4 /Alternate /DeviceCMYK"));
        assert!(text.contains("0 0 0 0 k"));
        assert!(!text.contains("/SMask"));
        // a press it doesn't know, and other formats, are refused
        let mut s = spec(Format::Tiff, &dir.join("x.tif"), 1);
        s.print = Some(PrintSpec {
            press: "newsprint".into(),
            profile: None,
            relative: true,
        });
        assert!(Job::begin(s).is_err());
        let mut s = spec(Format::Jpeg, &dir.join("x.jpg"), 1);
        s.print = Some(print());
        assert!(Job::begin(s).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn jobs_write_numbered_pictures_and_a_pdf_of_pages() {
        let dir = std::env::temp_dir().join(format!("krayumi-still-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let px = vec![128u8; 8 * 6 * 4];
        for f in [Format::Jpeg, Format::Webp, Format::Tiff, Format::Avif] {
            let mut job = Job::begin(spec(f, &dir.join("shot.png"), 2)).unwrap();
            job.frame(&px, 1).unwrap();
            job.frame(&px, 2).unwrap();
            let first = job.end().unwrap();
            assert!(
                first.ends_with(&format!("shot_0001.{}", f.extension())),
                "{first}"
            );
            assert!(dir.join(format!("shot_0003.{}", f.extension())).exists());
        }
        // an AVIF is an ISO media file of the AVIF brand
        let avif = std::fs::read(dir.join("shot_0001.avif")).unwrap();
        assert_eq!(&avif[4..12], b"ftypavif");
        // a PDF: one file, a page a drawing (held frames once)
        let mut job = Job::begin(spec(Format::Pdf, &dir.join("comic.png"), 3)).unwrap();
        for _ in 0..3 {
            job.frame(&px, 2).unwrap();
        }
        let path = job.end().unwrap();
        assert!(path.ends_with("comic.pdf"));
        let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
        assert!(text.contains("/Count 3"));
        // a comic book archive: one zip, a numbered PNG page a drawing (held frames once),
        // in order, on white
        let mut job = Job::begin(spec(Format::Cbz, &dir.join("comic.png"), 3)).unwrap();
        for _ in 0..3 {
            job.frame(&px, 2).unwrap();
        }
        let path = job.end().unwrap();
        assert!(path.ends_with("comic.cbz"));
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let names: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(sorted, ["page_001.png", "page_002.png", "page_003.png"]);
        let mut first = Vec::new();
        std::io::Read::read_to_end(&mut zip.by_name("page_001.png").unwrap(), &mut first).unwrap();
        assert!(first.starts_with(b"\x89PNG"));
        // cancelled: no half-written file left
        let mut job = Job::begin(spec(Format::Cbz, &dir.join("gone.cbz"), 3)).unwrap();
        job.frame(&px, 1).unwrap();
        job.cancel();
        assert!(!dir.join("gone.cbz").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
