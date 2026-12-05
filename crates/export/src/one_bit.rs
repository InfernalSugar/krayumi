//! Black-and-white pictures for print (1 bit a pixel), as manga pages go to the printer:
//! the picture scaled up to the printer's resolution between pixels, then inked where it's
//! darker than half, so screentone dots and lines come out crisp, not as grey.

use serde::Deserialize;

/// A 1-bit export: the printer's resolution, and how much bigger that is than the canvas's.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OneBit {
    /// the printer's dots an inch (written into the file)
    pub dpi: u32,
    /// output pixels per canvas pixel (a 350 dpi page at 600 dpi: 600 / 350)
    pub scale: f32,
}

/// The picture (straight RGBA8, `w`×`h`; see-through counts as white paper) as ink bits at
/// `scale`: rows packed 8 pixels a byte, the first in the top bit, 1 = ink. With the new
/// size.
pub fn bits(rgba: &[u8], w: u32, h: u32, scale: f32) -> (Vec<u8>, u32, u32) {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let (ow, oh) = (
        ((w as f32 * scale).round() as u32).max(1),
        ((h as f32 * scale).round() as u32).max(1),
    );
    if w == 0 || h == 0 {
        return (vec![0; ow.div_ceil(8) as usize * oh as usize], ow, oh);
    }
    // how dark each pixel is over white paper
    let dark: Vec<f32> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            let a = p[3] as f32 / 255.0;
            let c = [p[0], p[1], p[2]].map(|v| v as f32 / 255.0 * a + (1.0 - a));
            1.0 - (0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2])
        })
        .collect();
    let at = |x: i64, y: i64| -> f32 {
        let (x, y) = (x.clamp(0, w as i64 - 1), y.clamp(0, h as i64 - 1));
        dark[(y * w as i64 + x) as usize]
    };
    let stride = ow.div_ceil(8) as usize;
    let mut out = vec![0u8; stride * oh as usize];
    if scale < 1.0 {
        // smaller: each output pixel the average of the canvas pixels it covers (fine dots
        // don't vanish between samples)
        let span = |o: u32, n: u32| {
            let a = ((o as f32 / scale).floor() as u32).min(n - 1);
            let b = (((o + 1) as f32 / scale).ceil() as u32).clamp(a + 1, n);
            (a, b)
        };
        for (oy, r) in out.chunks_exact_mut(stride).enumerate() {
            let (y0, y1) = span(oy as u32, h);
            for ox in 0..ow {
                let (x0, x1) = span(ox, w);
                let mut sum = 0.0;
                for y in y0..y1 {
                    for x in x0..x1 {
                        sum += dark[(y * w + x) as usize];
                    }
                }
                if sum / ((y1 - y0) * (x1 - x0)) as f32 > 0.5 {
                    r[ox as usize / 8] |= 0x80 >> (ox % 8);
                }
            }
        }
        return (out, ow, oh);
    }
    for (oy, r) in out.chunks_exact_mut(stride).enumerate() {
        let sy = (oy as f32 + 0.5) / scale - 0.5;
        let (iy, fy) = (sy.floor() as i64, sy - sy.floor());
        for ox in 0..ow {
            let sx = (ox as f32 + 0.5) / scale - 0.5;
            let (ix, fx) = (sx.floor() as i64, sx - sx.floor());
            let top = at(ix, iy) + (at(ix + 1, iy) - at(ix, iy)) * fx;
            let bot = at(ix, iy + 1) + (at(ix + 1, iy + 1) - at(ix, iy + 1)) * fx;
            if top + (bot - top) * fy > 0.5 {
                r[ox as usize / 8] |= 0x80 >> (ox % 8);
            }
        }
    }
    (out, ow, oh)
}

/// A 1-bit PNG (grey, 1 = white as PNG has it), saying its resolution.
pub fn png(bits: &[u8], w: u32, h: u32, dpi: u32) -> Result<Vec<u8>, String> {
    let white_is_one: Vec<u8> = bits.iter().map(|b| !b).collect();
    let mut bytes = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut bytes, w, h);
        enc.set_color(png::ColorType::Grayscale);
        enc.set_depth(png::BitDepth::One);
        // (pixels a metre)
        let ppm = (dpi as f64 / 0.0254).round() as u32;
        enc.set_pixel_dims(Some(png::PixelDimensions {
            xppu: ppm,
            yppu: ppm,
            unit: png::Unit::Meter,
        }));
        let mut wr = enc.write_header().map_err(|e| e.to_string())?;
        wr.write_image_data(&white_is_one)
            .map_err(|e| e.to_string())?;
    }
    Ok(bytes)
}

/// A 1-bit TIFF (bilevel, PackBits, 1 = black: "white is zero"), saying its resolution.
pub fn tiff(bits: &[u8], w: u32, h: u32, dpi: u32) -> Vec<u8> {
    let stride = w.div_ceil(8) as usize;
    let mut data = Vec::new();
    for row in bits.chunks(stride) {
        packbits(row, &mut data);
    }
    let packed = data.len();
    // header, the data, then the directory
    let mut out = Vec::new();
    out.extend_from_slice(b"II*\0");
    // (offsets must be even: a pad byte after odd data)
    if data.len() % 2 == 1 {
        data.push(0);
    }
    let data_at = 8u32;
    let res_at = data_at + data.len() as u32;
    let ifd_at = res_at + 8;
    out.extend_from_slice(&ifd_at.to_le_bytes());
    out.extend_from_slice(&data);
    // the resolution as a fraction (dpi / 1), both ways
    out.extend_from_slice(&dpi.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    // (tag, type, count, value): 3 = SHORT, 4 = LONG, 5 = RATIONAL
    let entries: [(u16, u16, u32, u32); 12] = [
        (256, 4, 1, w),
        (257, 4, 1, h),
        (258, 3, 1, 1),
        (259, 3, 1, 32773),
        (262, 3, 1, 0),
        (273, 4, 1, data_at),
        (277, 3, 1, 1),
        (278, 4, 1, h),
        (279, 4, 1, packed as u32),
        (282, 5, 1, res_at),
        (283, 5, 1, res_at),
        (296, 3, 1, 2),
    ];
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    for (tag, kind, count, value) in entries {
        out.extend_from_slice(&tag.to_le_bytes());
        out.extend_from_slice(&kind.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        if kind == 3 {
            out.extend_from_slice(&(value as u16).to_le_bytes());
            out.extend_from_slice(&[0, 0]);
        } else {
            out.extend_from_slice(&value.to_le_bytes());
        }
    }
    out.extend_from_slice(&0u32.to_le_bytes());
    out
}

/// One row PackBits-compressed onto `out` (runs of the same byte, or bytes as they are).
fn packbits(row: &[u8], out: &mut Vec<u8>) {
    let mut i = 0;
    while i < row.len() {
        let mut run = 1;
        while i + run < row.len() && run < 128 && row[i + run] == row[i] {
            run += 1;
        }
        if run >= 2 {
            out.push((1i16 - run as i16) as i8 as u8);
            out.push(row[i]);
            i += run;
            continue;
        }
        // bytes as they are, until a run of two or more starts
        let start = i;
        while i < row.len() && i - start < 128 {
            if i + 1 < row.len() && row[i + 1] == row[i] {
                break;
            }
            i += 1;
        }
        let n = i - start;
        out.push((n - 1) as u8);
        out.extend_from_slice(&row[start..i]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unpack(mut d: &[u8], len: usize) -> Vec<u8> {
        let mut out = Vec::new();
        while out.len() < len {
            let n = d[0] as i8;
            if n >= 0 {
                out.extend_from_slice(&d[1..=n as usize + 1]);
                d = &d[n as usize + 2..];
            } else {
                out.extend(std::iter::repeat_n(d[1], (1 - n as i16) as usize));
                d = &d[2..];
            }
        }
        out
    }

    #[test]
    fn doubling_keeps_edges_crisp() {
        // left half black, right half see-through
        let mut px = vec![0u8; 4 * 4 * 4];
        for y in 0..4 {
            for x in 0..2 {
                let i = (y * 4 + x) * 4;
                px[i..i + 4].copy_from_slice(&[0, 0, 0, 255]);
            }
        }
        let (b, w, h) = bits(&px, 4, 4, 2.0);
        assert_eq!((w, h), (8, 8));
        assert!(b.iter().all(|&v| v == 0b1111_0000), "{b:?}");
    }

    #[test]
    fn halving_averages_fine_dots_instead_of_skipping_them() {
        // a 1-px checker: every other pixel black; halved it's 50% everywhere, so the
        // result follows the average (not all ink or all paper by where samples fell)
        let (w, h) = (8u32, 8u32);
        let mut px = vec![255u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                if (x + y) % 2 == 0 {
                    let i = ((y * w + x) * 4) as usize;
                    px[i..i + 3].copy_from_slice(&[0, 0, 0]);
                }
            }
        }
        // three in four black: inked everywhere at half size
        for y in 0..h {
            for x in 0..w {
                if x % 2 == 1 && y % 2 == 0 {
                    let i = ((y * w + x) * 4) as usize;
                    px[i..i + 3].copy_from_slice(&[0, 0, 0]);
                }
            }
        }
        let (b, bw, bh) = bits(&px, w, h, 0.5);
        assert_eq!((bw, bh), (4, 4));
        assert!(b.iter().all(|&v| v == 0b1111_0000), "{b:?}");
    }

    #[test]
    fn tiff_offsets_are_even() {
        for n in 1..6u32 {
            let b = vec![0b1010_1010u8; n as usize];
            let t = tiff(&b, n * 8, 1, 600);
            let ifd = u32::from_le_bytes(t[4..8].try_into().unwrap());
            assert_eq!(ifd % 2, 0, "{n}");
        }
    }

    #[test]
    fn packbits_reads_back() {
        let row: Vec<u8> = [0u8, 0, 0, 0, 1, 2, 3, 3, 9]
            .into_iter()
            .chain(std::iter::repeat_n(7, 300))
            .chain([1, 2])
            .collect();
        let mut d = Vec::new();
        packbits(&row, &mut d);
        assert_eq!(unpack(&d, row.len()), row);
        assert!(d.len() < row.len() / 10);
    }

    #[test]
    fn the_png_and_tiff_say_one_bit_and_their_resolution() {
        let (b, w, h) = bits(&[0, 0, 0, 255, 255, 255, 255, 255], 2, 1, 1.0);
        let p = png(&b, w, h, 600).unwrap();
        let dec = png::Decoder::new(std::io::Cursor::new(&p));
        let mut r = dec.read_info().unwrap();
        let info = r.info();
        assert_eq!(info.bit_depth, png::BitDepth::One);
        assert_eq!(info.color_type, png::ColorType::Grayscale);
        let dims = info.pixel_dims.unwrap();
        assert_eq!(dims.xppu, 23622);
        let mut buf = vec![0; r.output_buffer_size().unwrap()];
        r.next_frame(&mut buf).unwrap();
        // ink black (0), paper white (1)
        assert_eq!(buf[0] >> 6, 0b01);
        let t = tiff(&b, w, h, 600);
        assert_eq!(&t[..4], b"II*\0");
        // the image data: one row, ink then paper
        assert_eq!(unpack(&t[8..], 1), vec![0b1000_0000]);
    }
}
