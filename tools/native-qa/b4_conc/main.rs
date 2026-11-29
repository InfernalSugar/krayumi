//! Batch 4 QA: the engine's parallel dab path against the serial one, through the same
//! scenario. Built twice (`python3 -I tools/native-qa/b4_gate.py conc target/q10/conc`): once with crates/brush as the
//! app builds it (hokusai-core `parallel`: a dab's tiles blended on every core), once with a
//! copy of it without that feature (the serial path, as the browser build runs). Heavy brushes
//! at sizes whose dabs cover many tiles; plain, with radial symmetry, inside an elliptical
//! selection, both; then undo and redo. Each picture written as raw RGBA to <out>/<name>.rgba.

use hokusai::BrushSetting;

const W: u32 = 1600;
const H: u32 = 1200;

fn brush(dir: &str, id: &str, scale: f32, rgb: [u8; 3]) -> hokusai::Brush {
    let src = std::fs::read_to_string(format!("{dir}/{id}.myb")).unwrap();
    let mut b = hokusai::myb::from_str(&src).unwrap();
    let n = b.get(BrushSetting::Radius).base_value;
    b.get_mut(BrushSetting::Radius).base_value = n + scale.log2();
    b.get_mut(BrushSetting::OpaqueMultiply).base_value = 1.0;
    brush::set_brush_rgb(&mut b, rgb[0], rgb[1], rgb[2]);
    b
}

fn stroke(p: &mut brush::Painter, b: &hokusai::Brush, k: f32) {
    p.begin_stroke();
    for i in 0..=160 {
        let t = i as f32 / 160.0;
        let x = 250.0 + t * 1100.0;
        let y = 600.0 + (t * 9.0 + k).sin() * 300.0 * (0.4 + t);
        let pr = 0.2 + 0.75 * (t * 3.14).sin();
        p.stroke_to(
            b,
            x,
            y,
            pr,
            0.3 * (t * 4.0).sin(),
            0.0,
            if i == 0 { 0.0 } else { 0.006 },
        );
    }
    p.end_stroke(b);
    p.flush();
}

fn save(out: &str, name: &str, p: &brush::Painter) {
    std::fs::write(format!("{out}/{name}.rgba"), p.rgba()).unwrap();
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (dir, out) = (&a[1], &a[2]);
    std::fs::create_dir_all(out).unwrap();
    let ids = [
        "aotz-011-oilbrush",
        "aotz-073-surface-sketch",
        "dirty-fx-wet-line",
        "dirty-dirty-knife",
        "experimental-fur",
        "aotz-016-gouache",
        "aotz-020-water",
        "deevad-2b-pencil",
        "classic-blending-knife",
        "deevad-airbrush",
    ];
    let mut sel = vec![0u8; (W * H) as usize];
    for y in 0..H {
        for x in 0..W {
            let (dx, dy) = ((x as f32 - 760.0) / 560.0, (y as f32 - 640.0) / 380.0);
            if dx * dx + dy * dy < 1.0 {
                sel[(y * W + x) as usize] = 255;
            }
        }
    }
    for id in ids {
        for (case, sym, select) in [
            ("plain", false, false),
            ("sym", true, false),
            ("sel", false, true),
            ("symsel", true, true),
        ] {
            hokusai::brushmodes::reset_get_color_rng();
            let mut p = brush::Painter::new(W, H);
            let base = brush(dir, "classic-marker-fat", 6.0, [0xe8, 0x49, 0x2f]);
            stroke(&mut p, &base, 1.7);
            if sym {
                p.set_symmetry(Some(brush::Symmetry {
                    mode: brush::SymmetryMode::Radial(6),
                    cx: 800.0,
                    cy: 600.0,
                }));
            }
            if select {
                p.set_selection(&sel, 0);
            }
            let b = brush(dir, id, 4.0, [0x22, 0x33, 0x88]);
            stroke(&mut p, &b, 0.0);
            let n = format!("{id}-{case}");
            save(out, &format!("{n}-stroke"), &p);
            p.undo();
            p.flush();
            save(out, &format!("{n}-undo"), &p);
            p.redo();
            p.flush();
            save(out, &format!("{n}-redo"), &p);
            eprintln!("{n}");
        }
    }
}
