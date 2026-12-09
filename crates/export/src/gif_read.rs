//! An animated GIF's frames, each as the whole picture shows it (its part drawn over what the
//! last one left, as its disposal says) and how long it shows.

/// The most frames read from one GIF.
pub const MOST_FRAMES: usize = 2000;

/// A GIF's frames: its size, and each frame's straight RGBA (the GIF's size) with its delay
/// in hundredths of a second (as browsers show them: 0 or 1 is 10).
pub struct GifFrames {
    pub width: u32,
    pub height: u32,
    pub frames: Vec<(Vec<u8>, u16)>,
}

/// The frames of a GIF file, read up to [`MOST_FRAMES`]; `each` hears of every one read
/// (and may say stop by returning false).
pub fn read_gif(bytes: &[u8], mut each: impl FnMut(usize) -> bool) -> Result<GifFrames, String> {
    let mut opts = gif::DecodeOptions::new();
    opts.set_color_output(gif::ColorOutput::RGBA);
    let mut d = opts.read_info(bytes).map_err(|e| e.to_string())?;
    let (w, h) = (d.width() as usize, d.height() as usize);
    if w == 0 || h == 0 {
        return Err("it has no picture".into());
    }
    let mut canvas = vec![0u8; w * h * 4];
    let mut frames = Vec::new();
    while let Some(f) = d.read_next_frame().map_err(|e| e.to_string())? {
        let (fx, fy, fw, fh) = (
            f.left as usize,
            f.top as usize,
            f.width as usize,
            f.height as usize,
        );
        let before = (f.dispose == gif::DisposalMethod::Previous).then(|| canvas.clone());
        // its part over what's there (clear pixels leave it)
        for y in 0..fh {
            let cy = fy + y;
            if cy >= h {
                break;
            }
            for x in 0..fw {
                let cx = fx + x;
                if cx >= w {
                    break;
                }
                let s = &f.buffer[(y * fw + x) * 4..][..4];
                if s[3] != 0 {
                    canvas[(cy * w + cx) * 4..][..4].copy_from_slice(s);
                }
            }
        }
        let delay = if f.delay <= 1 { 10 } else { f.delay };
        frames.push((canvas.clone(), delay));
        // what's left for the next
        match f.dispose {
            gif::DisposalMethod::Background => {
                for y in fy..(fy + fh).min(h) {
                    for x in fx..(fx + fw).min(w) {
                        canvas[(y * w + x) * 4..][..4].fill(0);
                    }
                }
            }
            gif::DisposalMethod::Previous => {
                if let Some(b) = before {
                    canvas = b;
                }
            }
            _ => {}
        }
        if frames.len() >= MOST_FRAMES || !each(frames.len()) {
            break;
        }
    }
    if frames.is_empty() {
        return Err("it has no frames".into());
    }
    Ok(GifFrames {
        width: w as u32,
        height: h as u32,
        frames,
    })
}

/// How many timeline frames each GIF frame holds at `fps`: its delays added up and each
/// frame's end rounded, so the whole lasts as long as the GIF (to a frame) and none is
/// shorter than one frame.
pub fn holds(delays_cs: &[u16], fps: u32) -> Vec<u32> {
    let fps = fps.max(1) as f64;
    let mut out = Vec::with_capacity(delays_cs.len());
    let (mut t, mut shown) = (0f64, 0u32);
    for d in delays_cs {
        t += *d as f64 / 100.0;
        let end = ((t * fps).round() as u32).max(shown + 1);
        out.push(end - shown);
        shown = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 4×2 GIF of three frames: red whole (10 cs), then a green pixel at (1,0) over it
    /// (20 cs, then cleared to the background), then a blue pixel at (2,1) (delay 0 → 10).
    pub(crate) fn tiny_gif() -> Vec<u8> {
        let mut out = Vec::new();
        {
            let pal = [255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0];
            let mut e = gif::Encoder::new(&mut out, 4, 2, &pal).unwrap();
            e.set_repeat(gif::Repeat::Infinite).unwrap();
            let mut f = gif::Frame {
                width: 4,
                height: 2,
                buffer: std::borrow::Cow::Owned(vec![0; 8]),
                delay: 10,
                ..Default::default()
            };
            e.write_frame(&f).unwrap();
            f = gif::Frame {
                left: 1,
                top: 0,
                width: 1,
                height: 1,
                buffer: std::borrow::Cow::Owned(vec![1]),
                delay: 20,
                dispose: gif::DisposalMethod::Background,
                ..Default::default()
            };
            e.write_frame(&f).unwrap();
            f = gif::Frame {
                left: 2,
                top: 1,
                width: 1,
                height: 1,
                buffer: std::borrow::Cow::Owned(vec![2]),
                delay: 0,
                ..Default::default()
            };
            e.write_frame(&f).unwrap();
        }
        out
    }

    #[test]
    fn frames_come_whole_with_their_delays() {
        let g = read_gif(&tiny_gif(), |_| true).unwrap();
        assert_eq!((g.width, g.height, g.frames.len()), (4, 2, 3));
        let px = |f: usize, x: usize, y: usize| g.frames[f].0[(y * 4 + x) * 4..][..4].to_vec();
        assert_eq!(px(0, 1, 0), [255, 0, 0, 255]);
        assert_eq!(px(1, 1, 0), [0, 255, 0, 255]);
        assert_eq!(
            px(1, 0, 0),
            [255, 0, 0, 255],
            "the rest of the first frame stays"
        );
        // the green pixel was cleared to the background after its frame
        assert_eq!(px(2, 1, 0), [0, 0, 0, 0]);
        assert_eq!(px(2, 2, 1), [0, 0, 255, 255]);
        let delays: Vec<u16> = g.frames.iter().map(|f| f.1).collect();
        assert_eq!(delays, [10, 20, 10]);
        // stopping early
        assert_eq!(read_gif(&tiny_gif(), |n| n < 2).unwrap().frames.len(), 2);
        assert!(read_gif(b"GIF89a", |_| true).is_err());
    }

    #[test]
    fn holds_keep_the_gifs_length() {
        // 0.1 s, 0.2 s, 0.1 s at 24 fps: 2.4, 7.2, 9.6 → 2, 5, 3 frames (10 in all)
        assert_eq!(holds(&[10, 20, 10], 24), vec![2, 5, 3]);
        // very short frames each still show
        assert_eq!(holds(&[2, 2, 2], 12), vec![1, 1, 1]);
        // a long GIF of 7 cs frames keeps its length to a frame
        let d = vec![7u16; 100];
        let total: u32 = holds(&d, 24).iter().sum();
        assert!((total as f64 - 7.0 * 24.0).abs() <= 1.0, "{total}");
    }
}
