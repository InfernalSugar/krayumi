//! A stroke's last tiles, read back after the pen lifts (`read_later_kept`), are never lost
//! once the GPU has read them: letting the source go before they're taken (a frame that
//! stops showing that drawing, a layer moved off the GPU and back, a session's timeline
//! changing what a layer shows) keeps what was read, so the stroke still lands in the
//! painter (#1145: the drawer's lines vanished, and Draw together sent them with holes).
//! Skipped without a GPU.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use krayumi_gpu::{Compositor, Error, Gpu, TilePx};

fn gpu() -> Option<Gpu> {
    match Gpu::new() {
        Ok(g) => Some(g),
        Err(e @ (Error::NoLoader(_) | Error::NoDevice(_))) => {
            eprintln!("skipped: {e}");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

const TAG: u64 = 77;

fn compositor(gpu: &Gpu) -> Compositor {
    let lut: Vec<f32> = (0..=32768).map(|i| i as f32 / 32768.0).collect();
    Compositor::new(gpu, 256, 256, &lut, 64 << 20).unwrap()
}

fn ink() -> Box<TilePx> {
    Box::new([[[1000, 2000, 3000, 32768]; 64]; 64])
}

/// Read, done (in the ready list), then the source let go before the read is taken.
#[test]
fn a_finished_read_survives_its_source_being_let_go() {
    let Some(gpu) = gpu() else { return };
    let mut c = compositor(&gpu);
    let src = 42;
    c.put_tile(&gpu, src, (1, 1), Some(&ink())).unwrap();
    c.read_later_kept(&gpu, src, &[(1, 1), (2, 2)], TAG)
        .unwrap();
    c.flush_reads(&gpu).unwrap();
    assert!(!c.reads_waiting(), "the read is done");
    c.forget(src);
    let got = c
        .take_reads(TAG)
        .expect("the stroke's last tiles, still there");
    let inked = got.iter().find(|(k, _)| *k == (1, 1)).unwrap();
    assert_eq!(inked.1.as_ref().unwrap()[10][10], [1000, 2000, 3000, 32768]);
    assert!(got.iter().any(|(k, px)| *k == (2, 2) && px.is_none()));
}

/// Read asked for (not run yet), then the source let go: it's still read, then taken.
#[test]
fn an_asked_read_survives_its_source_being_let_go() {
    let Some(gpu) = gpu() else { return };
    let mut c = compositor(&gpu);
    let src = 43;
    c.put_tile(&gpu, src, (0, 0), Some(&ink())).unwrap();
    c.read_later_kept(&gpu, src, &[(0, 0)], TAG).unwrap();
    c.forget(src);
    c.flush_reads(&gpu).unwrap();
    let got = c.take_reads(TAG).expect("read after all");
    assert!(got[0].1.is_some());
}
