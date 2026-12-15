//! An adjustment worked out on another thread ([`brush::Painter::adjust_source`]) shows the
//! same pixels as the painter's own preview, and one for an ended session is left.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use brush::Painter;
use brush::adjust::ColourAdjust;
use brush::filters::Filter;

fn picture() -> (Painter, u32) {
    let mut p = Painter::new(300, 200);
    let rgba: Vec<u8> = (0..300 * 200)
        .flat_map(|i| [(i % 251) as u8, (i % 97) as u8, (i % 53) as u8, 255])
        .collect();
    let id = p.add_image_layer("Picture", &rgba);
    p.set_active_layer(id);
    (p, id)
}

#[test]
fn a_preview_from_another_thread_is_the_painters_own() {
    let adj = ColourAdjust {
        hue: 40.0,
        saturation: 0.2,
        brightness: 0.0,
        contrast: 0.3,
        blur: 6.0,
        recolour: None,
        tone: None,
        map: None,
        balance: None,
    };
    let f = Filter::MotionBlur {
        angle: 30.0,
        distance: 12.0,
    };
    let (mut a, id) = picture();
    assert!(a.adjust_begin());
    a.adjust_preview(adj);
    a.flush();
    let own = a.layer_rgba(id);
    a.filter_preview(f);
    a.flush();
    let own_filter = a.layer_rgba(id);
    a.adjust_cancel();

    let (mut b, id) = picture();
    assert!(b.adjust_begin());
    let src = b.adjust_source().unwrap();
    let t = std::thread::spawn(move || (src.colour(&adj), src.filter(&f)));
    let (colour, filtered) = t.join().unwrap();
    b.adjust_show_tiles(colour);
    b.flush();
    assert_eq!(b.layer_rgba(id), own, "the same adjustment");
    b.adjust_show_tiles(filtered);
    b.flush();
    assert_eq!(b.layer_rgba(id), own_filter, "the same filter");
    assert!(b.adjust_commit());
    // a preview for a session that's over is left
    let before = b.layer_rgba(id);
    assert!(b.adjust_begin());
    let old = b.adjust_source().unwrap().colour(&adj);
    b.adjust_cancel();
    b.adjust_show_tiles(old);
    b.flush();
    assert_eq!(b.layer_rgba(id), before);
}
