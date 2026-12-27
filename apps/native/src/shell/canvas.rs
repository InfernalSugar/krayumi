//! The canvas card: the white card the drawing sits in, and what's drawn over the drawing
//! (the design's pill and corner chip, review note pins) and its right-click menu.

use krayumi_gpu::Quad;
use krayumi_ui::text::Style;
use krayumi_ui::ui::{Frame, Rect, id};

use crate::shell::engine::frames::cuts::Camera;
use crate::shell::kit;
use crate::shell::view::View;
use crate::state::{Action, State, Tool, Workspace};

// (the theme's colours: light or dark, as Settings says)
fn desk() -> [f32; 4] {
    krayumi_ui::theme::current().desk
}
fn label() -> [f32; 4] {
    krayumi_ui::theme::current().label
}
fn paper() -> [f32; 4] {
    krayumi_ui::theme::current().paper
}
fn subtle() -> [f32; 4] {
    krayumi_ui::theme::current().subtle
}
fn tablist() -> [f32; 4] {
    krayumi_ui::theme::current().tablist
}

pub(crate) const MENU: &str = "canvas/menu";
const SETTINGS: &str =
    "M4 7h10M18 7h2M4 17h4M12 17h8M16 5a2 2 0 1 0 0.01 0ZM10 15a2 2 0 1 0 0.01 0Z";

/// The card and the document in it, through the view. Returns the document's area (the
/// card inside its edge), where the view is measured from.
pub fn card(f: &mut Frame, r: Rect, s: &mut State) -> Rect {
    let t = f.theme();
    f.put(Quad::rect(r.x, r.y, r.w, r.h, t.card).radius(24.0));
    let inner = r.inset(12.0);
    s.view.follow(inner);
    // smooth zoom: a step a pass until it's there
    if s.view.glide_step(inner) {
        f.again_at(std::time::Instant::now() + std::time::Duration::from_millis(6));
    }
    // playing through a camera: only what's inside it shows, fitted to the card
    if let Some((v, cam)) = play_view(s, inner) {
        played(f, r, inner, s, v, cam);
        play_badges(f, r, s);
        return inner;
    }
    // pixel art's colour cycling: the colours and how far round, for the frames drawn now
    match crate::shell::engine::pixel_art::cycle_now(s) {
        Some((cols, shift, next)) => {
            krayumi_gpu::set_cycle(&cols, shift);
            f.again_at(next);
        }
        None => krayumi_gpu::set_cycle(&[], 0),
    }
    let v = s.view;
    // (how it looks, the pixels being moved too: they're part of the picture)
    let (look, squint, vision) = (s.look.shader(), s.look.squint, s.look.vision.index());
    let cycling = s.pixel.on && s.pixel.cycle.on;
    // a subscriber's backdrop behind the page (S17-T20), else the desk's colour
    let outside = match crate::looks::backdrop(&s.settings) {
        Some(b) => {
            backdrop(f, r, b);
            [0.0; 4]
        }
        None if s.settings.desk_grid => {
            // (the desk, its grid over it, then the page over both: the canvas quad shows
            // nothing round the page, #1123)
            f.put(Quad::rect(r.x, r.y, r.w, r.h, desk()).radius(24.0));
            for q in desk_grid_quads(&v, inner, r) {
                f.put(q);
            }
            [0.0; 4]
        }
        None => desk(),
    };
    // the whole card shows the view (the desk round the document), its corners rounded
    f.put(
        Quad::canvas(
            [r.x, r.y, r.w, r.h],
            v.inverse_affine(inner, 1.0),
            [v.doc_w as f32, v.doc_h as f32],
            outside,
            sharp(s, v.zoom),
        )
        .radius(24.0)
        .look(look, squint)
        .vision(vision)
        .cycling(cycling),
    );
    // and its paper look, on screen only (the drawing, its exports and thumbnails keep
    // their own colours)
    if let Some(paper) = crate::looks::paper(&s.settings) {
        f.put(
            Quad::canvas_paper(
                [r.x, r.y, r.w, r.h],
                v.inverse_affine(inner, 1.0),
                [v.doc_w as f32, v.doc_h as f32],
                paper,
                sharp(s, v.zoom),
            )
            .look(look, squint)
            .vision(vision),
        );
    }
    // the reference video's frame (S23-T15): on a straight view, over the document
    video_frame(
        f,
        s,
        &v,
        [r.x, r.y, r.w, r.h],
        v.inverse_affine(inner, 1.0),
        [r.x, r.y, r.right(), r.bottom()],
    );
    // the light sources' preview: how the light falls, multiplied in (Guides › Light sources)
    light_frame(
        f,
        s,
        &v,
        [r.x, r.y, r.w, r.h],
        v.inverse_affine(inner, 1.0),
        [r.x, r.y, r.right(), r.bottom()],
    );
    // wrap-around: the picture again on every side, so the tile's seams show joined
    if s.tooling.guides.wrap {
        let m = v.inverse_affine(inner, 1.0);
        let (w, h) = (v.doc_w as f32, v.doc_h as f32);
        for (dx, dy) in [
            (-1.0, -1.0),
            (0.0, -1.0),
            (1.0, -1.0),
            (-1.0, 0.0),
            (1.0, 0.0),
            (-1.0, 1.0),
            (0.0, 1.0),
            (1.0, 1.0),
        ] {
            let mut n = m;
            n[4] -= dx * w;
            n[5] -= dy * h;
            f.put(
                Quad::canvas([r.x, r.y, r.w, r.h], n, [w, h], [0.0; 4], sharp(s, v.zoom))
                    .radius(24.0)
                    .look(look, squint)
                    .vision(vision)
                    .cycling(cycling),
            );
        }
    }
    // pixels being moved, over the document (the GPU moves them; nothing is redrawn):
    // distorted or warped, in projective pieces
    if let Some(mv) = s.moving
        && mv.shape != crate::shell::view::MoveShape::Plain
    {
        for (rect, h, src) in
            v.moving_pieces(inner, r, &mv, s.tooling.warp.as_ref().map(|w| &w.grid))
        {
            f.put(
                Quad::second_projective(rect, h, src, [mv.w as f32, mv.h as f32], sharp(s, v.zoom))
                    .look(look, squint)
                    .vision(vision)
                    .cycling(cycling),
            );
        }
    } else if let Some(mv) = s.moving
        && let Some(map) = v.moving_affine(inner, 1.0, &mv)
    {
        f.put(
            Quad::canvas(
                [r.x, r.y, r.w, r.h],
                map,
                [mv.w as f32, mv.h as f32],
                [0.0; 4],
                sharp(s, v.zoom),
            )
            .radius(24.0)
            .second()
            .look(look, squint)
            .vision(vision)
            .cycling(cycling),
        );
    }
    play_badges(f, r, s);
    inner
}

/// A subscriber's backdrop over the card `r` (behind the page): a pattern or a gradient.
fn backdrop(f: &mut Frame, r: Rect, b: crate::looks::Backdrop) {
    use crate::looks::Backdrop;
    let c = krayumi_ui::theme::hex;
    f.put(
        match b {
            Backdrop::Pattern(n, a, b) => Quad::pattern(r.x, r.y, r.w, r.h, n, c(a), c(b)),
            Backdrop::Gradient(a, b) => Quad::gradient(r.x, r.y, r.w, r.h, c(a), c(b), (0.6, 1.0)),
        }
        .radius(24.0),
    );
}

/// The reference video's frame showing now, multiplied into the canvas as on a light table
/// (S23-T15): the canvas again through the same `map` (so it turns, flips and zooms with
/// the view), the video's part of it only, inside `clip`.
fn video_frame(f: &mut Frame, s: &State, v: &View, rect: [f32; 4], map: [f32; 6], clip: [f32; 4]) {
    let (Some(p), Some(vr)) = (&s.video_pic, &s.video_ref) else {
        return;
    };
    let Some(uv) = f.picture_uv("canvas/video-ref", p.w, p.h, &p.rgba) else {
        return;
    };
    let tint = (vr.tint != crate::shell::engine::video_ref::Tint::Colour).then(|| vr.tint.rgb());
    f.put(
        Quad::canvas_video(
            rect,
            map,
            [v.doc_w as f32, v.doc_h as f32],
            sharp(s, v.zoom),
            uv,
            vr.opacity,
            tint,
        )
        .look(s.look.shader(), false)
        .vision(s.look.vision.index())
        .clip(clip),
    );
}

/// The light sources' light map, multiplied into the canvas on screen (only: never in the
/// drawing), through the same `map` as the canvas, inside `clip`.
fn light_frame(f: &mut Frame, s: &State, v: &View, rect: [f32; 4], map: [f32; 6], clip: [f32; 4]) {
    let Some(m) = &s.light_map else {
        return;
    };
    let l = &s.tooling.guides.lighting;
    if !l.showing() || s.playing {
        return;
    }
    let Some(uv) = f.picture_uv("canvas/light-map", m.w, m.h, &m.rgba) else {
        return;
    };
    f.put(
        Quad::canvas_light(
            rect,
            map,
            [v.doc_w as f32, v.doc_h as f32],
            sharp(s, v.zoom),
            uv,
            l.preview,
        )
        .look(s.look.shader(), false)
        .vision(s.look.vision.index())
        .clip(clip),
    );
}

/// While playing, the view that fits the camera in the card (upright, unflipped), and the
/// camera: the whole scene playing (every cut through its camera, the whole canvas for a cut
/// with none), or this cut when it has a camera. None: the view as it is.
pub fn play_view(s: &State, inner: Rect) -> Option<(View, Camera)> {
    if !s.playing {
        return None;
    }
    let cam = match &s.cuts.fx {
        Some(fx) => fx.camera,
        None => {
            // (a cut with no camera plays as it's viewed, unless it shakes or plays fast:
            // then through the whole canvas, shaken)
            let cut = s.cuts.open_cut();
            if cut.camera.is_none()
                && cut.shake.is_empty()
                && cut.camera_keys.is_empty()
                && s.cuts.fast.is_none()
            {
                return None;
            }
            crate::shell::engine::frames::cuts::camera_at(s, s.cuts.scene, s.cuts.cut, s.frame)
        }
    };
    let margin = 24.0;
    let zoom = ((inner.w - 2.0 * margin).max(1.0) / cam.w as f32)
        .min((inner.h - 2.0 * margin).max(1.0) / cam.h as f32);
    let v = View {
        zoom,
        angle: 0.0,
        flip: false,
        pan: (
            (s.view.doc_w as f32 / 2.0 - (cam.x + cam.w / 2.0) as f32) * zoom,
            (s.view.doc_h as f32 / 2.0 - (cam.y + cam.h / 2.0) as f32) * zoom,
        ),
        fitted: false,
        ..s.view
    };
    Some((v, cam))
}

/// The desk's grid (#1123): faint dots on a square grid in document pixels, so it pans,
/// zooms and turns with the canvas; its spacing doubles or halves with the zoom to stay
/// 24–48 screen px apart. Inside `card` (rounded corners left clear), and none on the
/// page itself.
pub fn desk_grid_quads(v: &crate::shell::view::View, inner: Rect, card: Rect) -> Vec<Quad> {
    let zoom = v.zoom.max(1e-4);
    let mut step = 64.0f32;
    while step * zoom < 24.0 {
        step *= 2.0;
    }
    while step * zoom > 48.0 {
        step /= 2.0;
    }
    // the card's corners back in the document: the span of grid points that can show
    let corners = [
        (card.x, card.y),
        (card.right(), card.y),
        (card.x, card.bottom()),
        (card.right(), card.bottom()),
    ]
    .map(|(x, y)| v.to_doc(inner, x, y));
    let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for (x, y) in corners {
        (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
    }
    let t = krayumi_ui::theme::current();
    // (the ink faintly: dark dots on a light desk, light ones on a dark one)
    let dot = krayumi_ui::theme::alpha(t.ink, if t.dark_mode { 0.10 } else { 0.12 });
    let clip = [
        card.x + 8.0,
        card.y + 8.0,
        card.right() - 8.0,
        card.bottom() - 8.0,
    ];
    let (i0, i1) = ((x0 / step).floor() as i64, (x1 / step).ceil() as i64);
    let (j0, j1) = ((y0 / step).floor() as i64, (y1 / step).ceil() as i64);
    let mut out = Vec::new();
    // (a cap: a turned view's span is wider than the card)
    if (i1 - i0) * (j1 - j0) > 400_000 {
        return out;
    }
    let (dw, dh) = (v.doc_w as f32, v.doc_h as f32);
    let d = 2.0;
    for j in j0..=j1 {
        for i in i0..=i1 {
            let (gx, gy) = (i as f32 * step, j as f32 * step);
            // (on the desk only: the page's see-through parts don't show the grid)
            if gx >= 0.0 && gy >= 0.0 && gx <= dw && gy <= dh {
                continue;
            }
            let (sx, sy) = v.to_screen(inner, gx, gy);
            if sx < clip[0] || sy < clip[1] || sx > clip[2] || sy > clip[3] {
                continue;
            }
            out.push(Quad::rect(sx - d / 2.0, sy - d / 2.0, d, d, dot).radius(d / 2.0));
        }
    }
    out
}

/// The frame playing through its camera: the desk round it, the camera's part of the canvas,
/// and over it a transition's darkening, white or held picture (a dissolve).
fn played(f: &mut Frame, r: Rect, inner: Rect, s: &State, v: View, cam: Camera) {
    f.put(Quad::rect(r.x, r.y, r.w, r.h, desk()).radius(24.0));
    let a = v.to_screen(inner, cam.x as f32, cam.y as f32);
    let b = v.to_screen(inner, (cam.x + cam.w) as f32, (cam.y + cam.h) as f32);
    let rr = [a.0, a.1, b.0 - a.0, b.1 - a.1];
    // (playing fast: the frame's picture, made small ahead, when it's made and no dissolve
    // holds the second picture, S23-T27)
    let fast = s
        .cuts
        .fast
        .as_ref()
        .and_then(|x| x.pic.as_ref())
        .filter(|_| s.cuts.fx.as_ref().is_none_or(|fx| fx.held.is_none()));
    let q = match fast {
        Some(pic) => Quad::canvas(
            rr,
            pic_map(rr, cam, (pic.w, pic.h), (v.doc_w, v.doc_h)),
            [pic.w as f32, pic.h as f32],
            desk(),
            false,
        )
        .second(),
        None => Quad::canvas(
            rr,
            v.inverse_affine(inner, 1.0),
            [v.doc_w as f32, v.doc_h as f32],
            desk(),
            sharp(s, v.zoom),
        ),
    };
    // (as it looks: grey, notan, a colour-blindness preview; playback too)
    f.put(
        q.look(s.look.shader(), s.look.squint)
            .vision(s.look.vision.index())
            .cycling(s.pixel.on && s.pixel.cycle.on),
    );
    // (the reference video plays along, inside the camera)
    video_frame(
        f,
        s,
        &v,
        rr,
        v.inverse_affine(inner, 1.0),
        [rr[0], rr[1], rr[0] + rr[2], rr[1] + rr[3]],
    );
    let Some(fx) = &s.cuts.fx else {
        return;
    };
    if let Some((held, alpha)) = &fx.held {
        // the held frame through its own camera, fitted in this one's place
        let hc = held.camera;
        let ([x, y, w, h], _) = hc.place((rr[2] as f64, rr[3] as f64));
        let (x, y) = (x + rr[0] as f64, y + rr[1] as f64);
        let kx = held.w as f64 / v.doc_w as f64;
        let ky = held.h as f64 / v.doc_h as f64;
        let (sx, sy) = (hc.w / w, hc.h / h);
        let map = [
            (sx * kx) as f32,
            0.0,
            0.0,
            (sy * ky) as f32,
            ((hc.x - x * sx) * kx) as f32,
            ((hc.y - y * sy) * ky) as f32,
        ];
        let q = Quad::canvas(
            [x as f32, y as f32, w as f32, h as f32],
            map,
            [held.w as f32, held.h as f32],
            [0.0; 4],
            false,
        );
        match fx.shape {
            // a wipe or an iris: the held picture whole, inside the shape (the incoming cut)
            // or outside it (the outgoing one)
            Some((sh, k, inside)) => {
                for c in shape_clips(rr, sh, k, inside) {
                    f.put(q.second_faded(1.0).clip(c));
                }
            }
            None => f.put(q.second_faded(*alpha)),
        }
    }
    if let Some(d) = fx.dim {
        f.put(Quad::rect(
            rr[0],
            rr[1],
            rr[2],
            rr[3],
            [0.0, 0.0, 0.0, 1.0 - d],
        ));
    }
    if let Some(w) = fx.white {
        f.put(Quad::rect(rr[0], rr[1], rr[2], rr[3], [1.0, 1.0, 1.0, w]));
    }
}

/// The map from the screen into a picture of the whole canvas (`pw` × `ph`, made from a
/// `dw` × `dh` canvas) that shows the camera `cam` in the screen rectangle `rr`.
pub fn pic_map(rr: [f32; 4], cam: Camera, (pw, ph): (u32, u32), (dw, dh): (u32, u32)) -> [f32; 6] {
    let kx = pw as f64 / dw.max(1) as f64;
    let ky = ph as f64 / dh.max(1) as f64;
    let sx = cam.w / rr[2].max(1e-3) as f64;
    let sy = cam.h / rr[3].max(1e-3) as f64;
    [
        (sx * kx) as f32,
        0.0,
        0.0,
        (sy * ky) as f32,
        ((cam.x - rr[0] as f64 * sx) * kx) as f32,
        ((cam.y - rr[1] as f64 * sy) * ky) as f32,
    ]
}

/// While playing: what's different about it, top left of the card: the pose test (keys
/// only, keys and breakdowns, S23-T26), and a quality below full with how many of its
/// pictures are made (S23-T27).
fn play_badges(f: &mut Frame, r: Rect, s: &State) {
    use crate::shell::engine::frames::fast::{POSES, QUALITIES};
    if !s.playing {
        return;
    }
    let mut said: Vec<(String, [f32; 4])> = Vec::new();
    let t = f.theme();
    if s.strips.play_poses > 0 {
        said.push((
            format!("Pose test · {}", POSES[s.strips.play_poses.min(2)]),
            t.coral,
        ));
    }
    if let Some(fx) = &s.cuts.fast {
        let ready = if fx.total > 0 && fx.ready < fx.total {
            format!(" · {} of {} frames ready", fx.ready, fx.total)
        } else {
            String::new()
        };
        said.push((
            format!("{}{ready}", QUALITIES[fx.quality.min(2)]),
            [0.93, 0.66, 0.20, 1.0],
        ));
    }
    // (bottom left: the brush's pill and the onion skin's are along the top)
    let mut x = r.x + 20.0;
    for (text, c) in said {
        let l = f.lay_out(
            &text,
            &krayumi_ui::text::Style::body(12.0, [1.0; 4]).weight(700),
            None,
        );
        let w = l.width + 20.0;
        let b = Rect::new(x, r.bottom() - 44.0, w, 26.0);
        f.put(Quad::rect(b.x, b.y, b.w, b.h, c).radius(13.0));
        f.put_text(&l, b.x + 10.0, b.y + 6.0);
        f.name_rect(&format!("canvas/badge/{text}"), b);
        x += w + 8.0;
    }
}

/// The clip rectangles ([x0, y0, x1, y1]) of a wipe or an iris `k` (0–1) of the way across
/// the frame `rr` (x, y, w, h on screen): inside the shape, or outside it. An iris is drawn
/// as thin bands, each clipped to the circle's width there.
pub fn shape_clips(
    rr: [f32; 4],
    shape: crate::shell::engine::frames::cuts::Shape,
    k: f32,
    inside: bool,
) -> Vec<[f32; 4]> {
    use crate::shell::engine::frames::cuts::Shape;
    let [x, y, w, h] = rr;
    let (x1, y1) = (x + w, y + h);
    match shape {
        Shape::Wipe => {
            let e = x + w * k.clamp(0.0, 1.0);
            vec![if inside {
                [x, y, e, y1]
            } else {
                [e, y, x1, y1]
            }]
        }
        Shape::Iris => {
            let (cx, cy) = (x + w / 2.0, y + h / 2.0);
            let r = k.clamp(0.0, 1.0) * (w * w + h * h).sqrt() / 2.0;
            let bands = 96;
            let bh = h / bands as f32;
            let mut v = Vec::new();
            for i in 0..bands {
                let (b0, b1) = (y + i as f32 * bh, y + (i + 1) as f32 * bh);
                let dy = ((b0 + b1) / 2.0 - cy).abs();
                let half = if dy < r {
                    (r * r - dy * dy).sqrt()
                } else {
                    0.0
                };
                if inside {
                    if half > 0.0 {
                        v.push([cx - half, b0, cx + half, b1]);
                    }
                } else if half <= 0.0 {
                    v.push([x, b0, x1, b1]);
                } else {
                    v.push([x, b0, cx - half, b1]);
                    v.push([cx + half, b0, x1, b1]);
                }
            }
            v
        }
    }
}

/// The rulers: a strip along the card's top and left, numbered in Settings' units.
fn rulers(f: &mut Frame, card: Rect, s: &State) {
    use crate::shell::engine::tools::guides::ruler_ticks;
    let t = f.theme();
    let inner = card.inset(12.0);
    let v = s.view;
    let (x0, y0) = v.to_screen(inner, 0.0, 0.0);
    let (x1, y1) = v.to_screen(inner, 1.0, 1.0);
    let (sx, sy) = (x1 - x0, y1 - y0);
    const W: f32 = 20.0;
    let (unit, ppi) = (s.settings.units.as_str(), s.dpi() as f32);
    let bg = krayumi_ui::theme::alpha(t.card, 0.92);
    f.put(Quad::rect(inner.x, inner.y, inner.w, W, bg));
    f.put(Quad::rect(inner.x, inner.y, W, inner.h, bg));
    let ink = krayumi_ui::theme::alpha(t.ink, 0.7);
    for (at, label) in ruler_ticks(x0 - inner.x, sx, inner.w, unit, ppi, 60.0) {
        let x = inner.x + at;
        if x < inner.x + W {
            continue;
        }
        let h = if label.is_some() { W * 0.6 } else { W * 0.3 };
        f.put(Quad::rect(x, inner.y + W - h, 1.0, h, ink));
        if let Some(l) = label {
            let lt = f.lay_out(&l, &Style::body(10.0, ink).weight(600), None);
            f.put_text(&lt, x + 3.0, inner.y + 1.0);
        }
    }
    for (at, label) in ruler_ticks(y0 - inner.y, sy, inner.h, unit, ppi, 60.0) {
        let y = inner.y + at;
        if y < inner.y + W {
            continue;
        }
        let w = if label.is_some() { W * 0.6 } else { W * 0.3 };
        f.put(Quad::rect(inner.x + W - w, y, w, 1.0, ink));
        if let Some(l) = label {
            let lt = f.lay_out(&l, &Style::body(10.0, ink).weight(600), None);
            f.put_text(&lt, inner.x + 2.0, y + 2.0);
        }
    }
}

/// What the pill says (for the checks).
#[cfg(test)]
pub fn pill_of(s: &State) -> (String, String, &'static str) {
    pill(s)
}

/// What the pill says in each workspace: its title, its line, its button's name.
fn pill(s: &State) -> (String, String, &'static str) {
    // the selection tools: which, and how they select
    let t = &s.tooling;
    let mode = ["New", "Add", "Subtract", "Intersect"][t.select_mode.min(3) as usize];
    // an image hose: its name and size
    if crate::shell::engine::hose::takes(s) {
        let name = s.hose.clone().unwrap_or_default();
        return (
            name,
            format!(
                "image hose · {}",
                crate::shell::engine::brushes::size_text(s.brush_px())
            ),
            "",
        );
    }
    // pixel art: the pixel pencil or eraser and its size
    if crate::shell::engine::pixel_art::takes(s) {
        let n = crate::shell::engine::pixel_art::size(s);
        let what = if s.tool == Tool::Eraser {
            "Pixel eraser"
        } else {
            "Pixel pencil"
        };
        return (what.into(), format!("{n} px · [ ] size"), "");
    }
    match s.tool {
        Tool::Select => {
            let shape = if t.ellipse {
                "Ellipse select"
            } else {
                "Rectangle select"
            };
            return (shape.into(), mode.into(), "Selection settings");
        }
        Tool::Wand => {
            return (
                "Magic wand".into(),
                format!(
                    "{mode} · {}%{}",
                    (t.wand_tolerance * 100.0).round(),
                    if t.wand_contiguous {
                        ""
                    } else {
                        " · colour range"
                    }
                ),
                "Selection settings",
            );
        }
        Tool::Lasso if s.workspace != Workspace::Colour => {
            return ("Lasso select".into(), mode.into(), "Selection settings");
        }
        Tool::Lasso => {
            let how = if t.lasso_erase { "erase" } else { "fill" };
            let more = [
                (t.lasso_smoothing > 0.0)
                    .then(|| format!("smoothing {}%", (t.lasso_smoothing * 100.0).round())),
                t.lasso_hard.then(|| "hard edges".to_string()),
            ];
            let mut how = vec![how.to_string()];
            how.extend(more.into_iter().flatten());
            return ("Lasso fill".into(), how.join(" · "), "Lasso fill settings");
        }
        Tool::Smudge => {
            return (
                format!(
                    "Smudge · {}",
                    crate::shell::engine::brushes::name(s.paint_brush())
                ),
                format!("strength {}%", (t.smudge_strength * 100.0).round()),
                "Smudge settings",
            );
        }
        Tool::Clone if t.clone_mode == crate::shell::engine::heal::SPOT => {
            return (
                "Spot heal".into(),
                "Brush over a spot: it fills from around it".into(),
                "Clone settings",
            );
        }
        Tool::Clone if t.clone_mode == crate::shell::engine::heal::PATCH => {
            return (
                "Patch".into(),
                "Drag the selection onto a clean area".into(),
                "Clone settings",
            );
        }
        Tool::Clone => {
            let how = if t.clone_from.is_none() || t.clone_setting {
                "Alt+click to set the source".to_string()
            } else {
                [
                    t.clone_aligned.then_some("aligned"),
                    t.clone_all_layers.then_some("all layers"),
                    t.clone_heal.then_some("heal"),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ")
            };
            return ("Clone".into(), how, "Clone settings");
        }
        Tool::Text => {
            let st = t.text.as_ref().map_or(&t.text_style, |x| &x.spec);
            let how = format!(
                "{} · {} px{}{}",
                st.font,
                st.size.round(),
                if st.bold { " · bold" } else { "" },
                if st.italic { " · italic" } else { "" }
            );
            return ("Text".into(), how, "Text settings");
        }
        Tool::Lines => {
            let n = t.line_sel.as_ref().map_or(0, |x| x.ids.len());
            let how = if n == 0 {
                "Tap a line, or drag a box · Shift: add".to_string()
            } else {
                format!(
                    "{n} line{} picked · drag to move, corners to scale",
                    if n == 1 { "" } else { "s" }
                )
            };
            return ("Vector select".into(), how, "Vector select settings");
        }
        Tool::Measure => {
            let how = t
                .measure
                .map(crate::shell::engine::tools::measure_text)
                .unwrap_or_else(|| "Drag to measure · Shift: 15° steps".into());
            // (no settings: no button)
            return ("Measure".into(), how, "");
        }
        Tool::Pen => {
            let n = t.pen.anchors.len();
            let how = match n {
                0 => "Click for corners, drag for curves".to_string(),
                _ if t.pen.closed => format!("{n} points, closed · Enter: stroke"),
                _ => format!("{n} point{} · Enter: stroke", if n == 1 { "" } else { "s" }),
            };
            return ("Pen tool".into(), how, "Pen tool settings");
        }
        Tool::Gradient => {
            return (
                format!("{} gradient", t.gradient_shape.name()),
                if t.gradient_ramp.is_some() {
                    "its own colours · Shift: 45° steps"
                } else if t.gradient_end.is_some() {
                    "to a colour · Shift: 45° steps"
                } else {
                    "to see-through · Shift: 45° steps"
                }
                .into(),
                "Gradient settings",
            );
        }
        Tool::Liquify => {
            return (
                "Liquify".into(),
                format!(
                    "size {} · strength {}%",
                    t.liquify_size.round(),
                    (t.liquify_strength * 100.0).round()
                ),
                "Liquify settings",
            );
        }
        Tool::Transform => {
            use crate::shell::view::MoveShape;
            if let Some(w) = &t.warp {
                use crate::shell::engine::tools::warps::WarpKind;
                let how = match &w.kind {
                    WarpKind::Mesh(_) => "Drag a point or its handles · Enter keeps it",
                    WarpKind::Puppet(_) => "Click to pin · drag a pin · Alt+drag turns it",
                    WarpKind::Perspective(_, true) => "Drag the planes' corners onto the picture",
                    WarpKind::Perspective(..) => "Pull the corners to a new perspective",
                };
                return (w.name().into(), how.into(), "Transform settings");
            }
            let how = match t.transform.map(|b| b.shape) {
                Some(MoveShape::Distort(_)) => "Distort: drag a corner",
                Some(MoveShape::Grid(_)) => "Warp",
                Some(MoveShape::Warp(_)) => "Warp: drag the grid's points",
                Some(MoveShape::Plain) => "Move, scale, turn · Ctrl+drag a corner: distort",
                None => "Nothing to move",
            };
            return ("Transform".into(), how.into(), "Transform settings");
        }
        _ => {}
    }
    match s.workspace {
        Workspace::Colour => (
            format!("Fill: {}", s.colour_name),
            "close gaps 3 px".into(),
            "Fill settings",
        ),
        Workspace::Review => (
            format!("{} · take 3", s.cut_name),
            "sent for review today".into(),
            // (Review has no settings of its own: no button)
            "",
        ),
        _ => {
            let brush = crate::shell::engine::brushes::name(s.paint_brush());
            (
                brush,
                format!(
                    "{} · {}%",
                    crate::shell::engine::brushes::size_text(s.brush_px()),
                    s.panel.opacity.round()
                ),
                "Brush settings",
            )
        }
    }
}

/// The corner chip's text.
fn corner(s: &State) -> String {
    match s.workspace {
        // (none yet: said so, never "Drawing 1 of 0")
        Workspace::Colour if s.drawings == 0 => "No drawings yet".into(),
        Workspace::Colour => format!("Drawing {} of {}", s.drawing + 1, s.drawings),
        Workspace::Review => {
            let n = s.notes.iter().filter(|n| n.frame == s.frame).count();
            format!("{n} note{} on this frame", if n == 1 { "" } else { "s" })
        }
        Workspace::Draw | Workspace::Animate | Workspace::Everything if s.onion => {
            // as the engine shows it (frames::onion_entries)
            let o = &s.settings.onion;
            let mut t = format!("Onion skin: {} before · {} after", o.before, o.after);
            if o.all_layers() {
                t.push_str(" · every layer");
            } else if s.together.everyones && s.together.live() {
                t.push_str(" · everyone’s");
            }
            if o.keys_only {
                t.push_str(" · keys");
            }
            t
        }
        _ => "Onion skin off".into(),
    }
}

/// The pill's right-click menu, and its one item.
const PILL_MENU: &str = "canvas/pill-menu";
const HIDE_PILL: &str = "Hide the brush name";

/// Over the drawing: the pill (top left), the corner chip (top right), the review pins,
/// and the right-click menu.
pub fn overlays(f: &mut Frame, card: Rect, s: &mut State) {
    let t = f.theme();
    // the header's View menu: its view items are this card's
    if let Some(item) = s.header.view_item.take() {
        view_item(s, card, &item);
    }
    // rulers along the top and the left (while the view isn't turned), in Settings' units
    if s.settings.rulers && s.view.angle.abs() < 1e-4 {
        rulers(f, card, s);
    }
    pixel_grid(f, card, s);
    // where the pill and the chip go: the card's top corners, or in the canvas-first
    // interface the room under its corners' controls
    let ui = labels_room(card);
    // the pill (Studio; Simple mode has none: the brush is changed in its card, and the
    // first-run tour shows how, #1113)
    let (x, y) = (ui.x + 16.0, ui.y + 14.0);
    let h = 44.0;
    // (Simple mode shows it only while Help's Show me points at it)
    let pointed = s
        .spotlight
        .as_ref()
        .is_some_and(|sp| sp.element.as_deref() == Some("canvas/pill"));
    // (Settings › Brushes › Brush name over the canvas can hide it: a right-click on it too)
    if (!crate::shell::mode::simple(&s.settings) && s.settings.brush_pill) || pointed {
        // the pill
        let (title, line, button) = pill(s);
        let tl = f.lay_out(&title, &Style::display(15.0, t.ink).weight(600), None);
        let ll = f.lay_out(&line, &Style::body(13.0, subtle()).weight(600), None);
        let has_button = !button.is_empty();
        let w = 14.0 + tl.width + 8.0 + ll.width + if has_button { 8.0 + 32.0 + 8.0 } else { 14.0 };
        kit::glass(f, Rect::new(x, y, w, h), h / 2.0);
        // (a press on the pill is its own: its button, never a dot under it)
        s.canvas_ui.push(Rect::new(x, y, w, h));
        // (a right-click on it: hide it)
        f.context_area(PILL_MENU, Rect::new(x, y, w, h));
        f.put_text(&tl, x + 14.0, y + (h - tl.height) / 2.0);
        f.put_text(&ll, x + 14.0 + tl.width + 8.0, y + (h - ll.height) / 2.0);
        let b = Rect::new(x + w - 8.0 - 32.0, y + 6.0, 32.0, 32.0);
        let res = if has_button {
            f.interact(id("canvas/pill"), b)
        } else {
            Default::default()
        };
        if has_button {
            f.put(
                Quad::rect(
                    b.x,
                    b.y,
                    b.w,
                    b.h,
                    if res.hovered { tablist() } else { t.card },
                )
                .radius(16.0),
            );
            f.icon_stroked(SETTINGS, b.x + 7.0, b.y + 7.0, 18.0, t.ink, 2.2);
        }
        if res.clicked {
            s.actions.push(Action::Other(button.into()));
        }
        if res.hovered {
            f.tooltip(id("canvas/pill"), button, b);
        }
    }
    if f.menu(PILL_MENU, |m| {
        m.item(HIDE_PILL, "");
    })
    .is_some_and(|i| i == HIDE_PILL)
    {
        s.settings.brush_pill = false;
        s.project.note = "The brush's name is hidden: Settings › Brushes › Brush name over the canvas brings it back.".into();
    }
    pixel_bar(f, x, y + h + 8.0, s);
    thick_bar(f, x, y + h + 8.0, s);
    // the corner chip
    let cl = f.lay_out(&corner(s), &Style::body(13.0, label()).weight(600), None);
    let (cw, ch) = (cl.width + 28.0, cl.height + 16.0);
    let mut cx = ui.right() - 16.0 - cw;
    // (a floating card over its place: it goes left of the card, where there's room)
    let cy = ui.y + 14.0;
    for _ in 0..4 {
        let Some(c) = s.panel.cards_shown.iter().find(|c| {
            c.x < cx + cw + 8.0 && c.right() + 8.0 > cx && c.y < cy + ch && c.bottom() > cy
        }) else {
            break;
        };
        let left = c.x - 8.0 - cw;
        if left < ui.x + ui.w / 2.0 {
            break;
        }
        cx = left;
    }
    // (only when it says something: onion skin off isn't news, so nothing shows)
    let said = corner(s);
    if said != "Onion skin off" {
        kit::glass(f, Rect::new(cx, ui.y + 14.0, cw, ch), ch / 2.0);
        f.put_text(&cl, cx + 14.0, ui.y + 22.0);
    }
    // review: the Comment button (as a review tool's: on, a click on the drawing leaves
    // a note right there), and pins for the notes on this frame where they were left
    // (every workspace: the pins while View › Note pins is on, and a note being left)
    let in_review = s.workspace == Workspace::Review;
    if in_review || s.settings.note_pins || s.panel.commenting {
        // (comment mode's area first: the button and pins over it, interacted later, win)
        let area = s
            .panel
            .commenting
            .then(|| f.interact(id("canvas/comment-area"), card));
        if in_review {
            comment_button(f, ui, cx, s);
        }
        let shown = in_review || s.settings.note_pins;
        let here: Vec<usize> = (0..s.notes.len())
            .filter(|&i| shown && crate::shell::notes_ui::shows_on(&s.notes[i], s.frame))
            .collect();
        let mut spread = 0;
        for &i in &here {
            // (its tip, the square corner, on the place it was left; an older note with no
            // place: spread over the card)
            let (px, py) = match s.notes[i].at {
                Some((dx, dy)) => {
                    let (sx, sy) = s.view.to_screen(card, dx, dy);
                    (sx, sy - 32.0)
                }
                None => {
                    let k = spread as f32;
                    spread += 1;
                    (
                        card.x + card.w * (0.53 + 0.1 * k),
                        card.y + card.h * (0.38 + 0.32 * k),
                    )
                }
            };
            if !card.contains(px + 16.0, py + 16.0) {
                continue;
            }
            let r = Rect::new(px, py, 32.0, 32.0);
            s.canvas_ui.push(r);
            let res = f.interact(id(&format!("canvas/pin/{i}")), r);
            f.put(
                Quad::rect(r.x, r.y + 4.0, 32.0, 32.0, [0.09, 0.09, 0.1, 0.25])
                    .radius(16.0)
                    .shadow(6.0),
            );
            // a speech-bubble pin: round, with its bottom-left corner square
            f.put(Quad::rect(r.x, r.y, 32.0, 32.0, t.card).radius(16.0));
            f.put(Quad::rect(r.x, r.y + 16.0, 16.0, 16.0, t.card).radius(4.0));
            // (a note dealt with: faded)
            let pc = if s.notes[i].resolved {
                krayumi_ui::theme::alpha(s.notes[i].colour, 0.35)
            } else {
                s.notes[i].colour
            };
            f.put(Quad::rect(r.x + 3.0, r.y + 3.0, 26.0, 26.0, pc).radius(13.0));
            f.put(Quad::rect(r.x + 3.0, r.y + 16.0, 13.0, 13.0, pc).radius(2.0));
            let n = f.lay_out(
                &(i + 1).to_string(),
                &Style::body(13.0, t.card).weight(700),
                None,
            );
            f.put_text(
                &n,
                r.x + (32.0 - n.width) / 2.0,
                r.y + (32.0 - n.height) / 2.0,
            );
            if res.clicked {
                s.panel.note = Some(i);
                if !s.notes[i].whole {
                    s.actions.push(Action::GoToFrame(s.notes[i].frame));
                }
                // (outside Review, where no panel lists them: the Notes window)
                if !in_review {
                    s.notes_ui.open = true;
                }
            }
            if res.hovered {
                f.tooltip(
                    id(&format!("canvas/pin/{i}")),
                    &format!(
                        "Note {} by {}: {}",
                        i + 1,
                        s.notes[i].author,
                        s.notes[i].text
                    ),
                    r,
                );
            }
        }
        comment_here(f, card, s, area);
    } else {
        s.panel.commenting = false;
        s.panel.comment_at = None;
    }
    // right-click: the canvas menu; in Review, what to do with the frame being reviewed
    // (outside Review: the quick ring, whose "More" is this menu)
    if s.workspace == Workspace::Review {
        f.context_area(MENU, card);
    } else {
        f.context_area(crate::shell::ring::RING, card);
    }
    // the open cut's camera, then the tools' overlays, the selection's menu (instead of this
    // one inside it), their keys
    crate::shell::artboards_ui::outlines(f, card, card.inset(12.0), s);
    crate::shell::sprite_ui::overlay(f, card, card.inset(12.0), s);
    crate::shell::scenes_ui::overlay(f, card, card.inset(12.0), s);
    crate::shell::engine::tools::overlay::draw(f, card, s);
    drop_card(f, card, s);
    rasterize_card(f, card, s);
    import_card(f, card, s);
    let review = s.workspace == Workspace::Review;
    let pins = s.settings.note_pins;
    let hints = s.tooling.clone();
    let hint = |item: &str, fallback: &str| {
        hints
            .menu_hint(item)
            .unwrap_or_else(|| fallback.to_string())
    };
    let frame = s.frame + 1;
    let look = s.look;
    let wrap = s.tooling.guides.wrap;
    let (sym, copies) = (
        s.tooling.symmetry(),
        s.tooling.guides.symmetry.n.round() as u32,
    );
    crate::shell::ring::draw(f, s, MENU);
    crate::shell::ring::brushes(f, s);
    let kept: Vec<String> = s.selections.iter().map(|k| k.name.clone()).collect();
    let picked = f.menu(MENU, |m| {
        if review {
            m.head(&format!("Frame {frame}"));
            m.item("Add a note here", "N");
            m.item("Copy a link to this frame", "");
            m.separator();
            m.item(
                if pins {
                    "Hide note pins"
                } else {
                    "Show note pins"
                },
                "",
            );
            m.item("Reset view", "0");
            return;
        }
        // (wide enough for its rows of choices to stay short: the menu fits the screen)
        m.min_width(340.0);
        m.head("Canvas");
        m.item("Paste", "Ctrl+V");
        m.item("Select all", "Ctrl+A");
        m.item(crate::shell::engine::tools::overlay::QUICK_MASK, "Q");
        crate::shell::engine::tools::overlay::load_menu(m, &kept);
        m.separator();
        // (one level, #1109: sections with headings, a few short choices as chips in a row,
        // longer lists (radial copies) in the Guides settings)
        m.head("Guides");
        m.item("Guides", &hint("Guides", "Grid · Perspective · Rulers"));
        m.item(crate::shell::artboards_ui::ITEM, "");
        m.item(crate::shell::paint3d_ui::ITEM, "");
        m.item(crate::shell::mannequin_ui::ITEM, "");
        {
            use crate::shell::engine::tools::Sym;
            m.head("Symmetry");
            let names: Vec<(String, String, bool)> =
                [Sym::Off, Sym::Vertical, Sym::Horizontal, Sym::Both]
                    .iter()
                    .map(|x| {
                        (
                            x.name().to_string(),
                            format!("Symmetry › {}", x.name()),
                            *x == sym,
                        )
                    })
                    .chain(std::iter::once((
                        if sym == Sym::Radial {
                            format!("Radial ×{copies}…")
                        } else {
                            "Radial…".to_string()
                        },
                        format!("Symmetry › {RADIAL_CUSTOM}"),
                        sym == Sym::Radial,
                    )))
                    .collect();
            let chips: Vec<(&str, &str, bool)> = names
                .iter()
                .map(|(l, v, on)| (l.as_str(), v.as_str(), *on))
                .collect();
            m.chips(&chips);
        }
        m.item("Snap to guides", &hint("Snap to guides", "✓"));
        m.item(
            crate::shell::engine::tools::WRAP,
            if wrap { "✓" } else { "" },
        );
        if wrap {
            m.item(crate::shell::engine::files::TILE_PREVIEW, "");
        }
        m.separator();
        m.head("View");
        {
            // (the usual turns; 45° and the rest in Quick find and the keys)
            let rot: Vec<(String, String)> = ROTATIONS
                .iter()
                .filter(|(t, _)| !t.starts_with("45"))
                .map(|(t, _)| (t.to_string(), format!("Rotate view › {t}")))
                .collect();
            let chips: Vec<(&str, &str, bool)> = rot
                .iter()
                .map(|(l, v)| (l.as_str(), v.as_str(), false))
                .collect();
            m.chips(&chips);
        }
        m.item("Flip view", "H");
        m.item("Reset view", "0");
        // (a sketchbook's own: no bar over the page any more, its view is the canvas's)
        if s.sketch.on {
            m.separator();
            m.head("Sketchbook");
            m.item(SKETCH_FIT, "0");
            m.item(SKETCH_FRAME, "");
        }
        m.separator();
        m.head("Check the picture");
        m.chips(&[
            ("Greyscale", "Grayscale view", look.grey),
            ("Squint", "Squint view", look.squint),
            (
                "Notan 2",
                if look.notan == 2 {
                    "Notan view › Off"
                } else {
                    "Notan view › 2 tones"
                },
                look.notan == 2,
            ),
            (
                "Notan 3",
                if look.notan == 3 {
                    "Notan view › Off"
                } else {
                    "Notan view › 3 tones"
                },
                look.notan == 3,
            ),
        ]);
        {
            // colour-blind views, as short chips ("No green" for Deuteranopia's)
            use colour::vision::Vision;
            m.head(COLOUR_BLIND);
            let chips: Vec<(String, String, bool)> = Vision::ALL
                .iter()
                .map(|v| {
                    let label = v.label();
                    let short = label
                        .split_once('(')
                        .map_or(label, |(_, r)| r.trim_end_matches(')'));
                    let mut c = short.chars();
                    let short = c
                        .next()
                        .map_or_else(String::new, |f| f.to_uppercase().chain(c).collect());
                    (
                        short,
                        format!("{COLOUR_BLIND} › {label}"),
                        *v == look.vision,
                    )
                })
                .collect();
            let chips: Vec<(&str, &str, bool)> = chips
                .iter()
                .map(|(l, v, on)| (l.as_str(), v.as_str(), *on))
                .collect();
            m.chips(&chips);
        }
        m.separator();
        m.item("Record timelapse", &hint("Record timelapse", "●"));
        m.item("Watch the timelapse…", "");
    });
    if let Some(item) = picked
        && !view_item(s, card, &item)
        && !crate::shell::notes_ui::canvas_item(s, &item)
    {
        // (Guides: their settings, under the pill; Symmetry's choice: the engine's)
        let item = if item == "Guides" {
            "Guides settings".to_string()
        } else if item == format!("Symmetry › {RADIAL_CUSTOM}") {
            // radial on (keeping its count), and the settings with the Copies slider (on
            // their Symmetry tab)
            f.set_value(crate::shell::engine::tools::overlay::GUIDES_TAB, 2.0);
            if sym != crate::shell::engine::tools::Sym::Radial {
                s.actions
                    .push(Action::Other(format!("Symmetry: radial {copies}")));
            }
            "Guides settings".to_string()
        } else if let Some(c) = item.strip_prefix("Symmetry › ") {
            match c.strip_prefix("Radial ×") {
                Some(n) => format!("Symmetry: radial {n}"),
                None => format!("Symmetry: {}", c.to_lowercase()),
            }
        } else {
            crate::shell::engine::tools::overlay::loaded_item(item)
        };
        s.actions.push(Action::Other(item));
    }
    // the brush's size keys (not while typing): ] bigger, [ smaller (×1.25, as the current
    // app)
    if !f.typing() {
        use crate::shell::engine::brushes as br;
        for (key, bigger) in [("bracketright", true), ("bracketleft", false)] {
            if f.take_key(key, false) {
                // (pixel art: the pixel pencil's own size, a pixel a press)
                if crate::shell::engine::pixel_art::takes(s) {
                    crate::shell::engine::pixel_art::step_size(s, bigger);
                } else {
                    s.brush_scale = br::size_step(s.brush_scale, bigger, s.settings.max_brush_size);
                }
            }
        }
    }
    // the view's keys (not while typing): 0 fits, 1 is 100 %, H flips, + and − zoom, 4 and
    // 6 turn it, 5 straightens it
    if !f.typing() {
        for (key, item) in [
            ("0", "Reset view"),
            ("1", "Actual size"),
            ("h", "Flip view"),
            ("plus", "Zoom in"),
            ("equal", "Zoom in"),
            ("KP_Add", "Zoom in"),
            ("minus", "Zoom out"),
            ("KP_Subtract", "Zoom out"),
            ("4", "Rotate left"),
            ("6", "Rotate right"),
            ("5", "Straighten view"),
        ] {
            if f.take_key(key, false) {
                view_item(s, card, item);
            }
        }
        // Ctrl+Y: grey on and off while painting (values at a glance)
        if f.take_key("y", true) {
            view_item(s, card, "Grayscale view");
        }
    }
}

/// Canvas pixels shown as squares (no smoothing between them): from 200 %, or from 100 %
/// in pixel art.
pub fn sharp(s: &State, zoom: f32) -> bool {
    zoom >= 2.0 || (s.pixel.on && zoom >= 1.0)
}

/// Pixel art's quick settings under the brush's pill, while a tool it changes is in hand:
/// pixel-perfect lines, the dither (off, 25, 50, 75 %), only the palette's colours.
fn pixel_bar(f: &mut Frame, x: f32, y: f32, s: &mut State) {
    use crate::shell::engine::pixel_art as pa;
    if !s.pixel.on || !matches!(s.tool, Tool::Brush | Tool::Eraser | Tool::Fill) {
        return;
    }
    let t = f.theme();
    let dither = match s.pixel.dither {
        0 | 16 => "Dither: off".to_string(),
        k => format!("Dither: {} %", k as u32 * 100 / 16),
    };
    let chips: [(&str, String, bool); 4] = [
        (
            "canvas/pixel/perfect",
            "Pixel-perfect".into(),
            s.pixel.perfect,
        ),
        (
            "canvas/pixel/dither",
            dither,
            !matches!(s.pixel.dither, 0 | 16),
        ),
        (
            "canvas/pixel/palette",
            "Palette only".into(),
            s.pixel.limit_palette,
        ),
        (
            "canvas/pixel/cycle",
            "Cycle colours".into(),
            s.pixel.cycle.on,
        ),
    ];
    let h = 34.0;
    let lead = f.lay_out("Pixel art", &Style::body(12.0, subtle()).weight(700), None);
    let mut w = 12.0 + lead.width + 8.0;
    let laid: Vec<_> = chips
        .iter()
        .map(|(_, text, on)| {
            f.lay_out(
                text,
                &Style::body(12.0, if *on { t.on_ink } else { t.ink }).weight(600),
                None,
            )
        })
        .collect();
    for l in &laid {
        w += l.width + 20.0 + 4.0;
    }
    w += 4.0;
    let bar = Rect::new(x, y, w, h);
    kit::glass(f, bar, h / 2.0);
    s.canvas_ui.push(bar);
    f.put_text(&lead, x + 12.0, y + (h - lead.height) / 2.0);
    let mut cx = x + 12.0 + lead.width + 8.0;
    for ((name, _, on), l) in chips.iter().zip(&laid) {
        let r = Rect::new(cx, y + 4.0, l.width + 20.0, h - 8.0);
        let res = f.interact(id(name), r);
        let bg = if *on {
            t.ink
        } else if res.hovered {
            tablist()
        } else {
            t.card
        };
        f.put(Quad::rect(r.x, r.y, r.w, r.h, bg).radius(r.h / 2.0));
        f.put_text(l, r.x + 10.0, r.y + (r.h - l.height) / 2.0);
        if res.clicked {
            let act = match *name {
                "canvas/pixel/perfect" => pa::PERFECT.to_string(),
                "canvas/pixel/palette" => pa::LIMIT.to_string(),
                "canvas/pixel/cycle" => {
                    let c = s.pixel.cycle;
                    if c.on {
                        pa::CYCLE_OFF.to_string()
                    } else {
                        format!("{}{} {} {}", pa::CYCLE, c.from, c.to, c.speed)
                    }
                }
                _ => {
                    let next = match s.pixel.dither {
                        0 | 16 => 4,
                        4 => 8,
                        8 => 12,
                        _ => 0,
                    };
                    format!("{}{next}", pa::DITHER)
                }
            };
            s.actions.push(Action::Other(act));
        }
        if res.hovered {
            let tip = match *name {
                "canvas/pixel/perfect" => "Lines without doubled corners (a 1 px brush)",
                "canvas/pixel/palette" => "Paint only the palette's nearest colour",
                "canvas/pixel/cycle" => {
                    "Palette colours going round (which ones and how fast: Project settings)"
                }
                _ => "An ordered dither pattern: click for 25, 50, 75 % or off",
            };
            f.tooltip(id(name), tip, r);
        }
        cx += r.w + 4.0;
    }
}

/// Thick paint's bar under the brush's pill, while the Brush paints oil on a thick-paint
/// layer: Dry, where the light comes from (a click: the next of eight), how strong.
fn thick_bar(f: &mut Frame, x: f32, y: f32, s: &mut State) {
    use crate::shell::engine::impasto as im;
    let lid = s.sheet.tracks.get(s.active_layer).map_or(0, |t| t.layer);
    if s.tool != Tool::Brush
        || s.hose.is_some()
        || s.pixel.on
        || !s.thick.iter().any(|t| t.colour == lid)
    {
        return;
    }
    let t = f.theme();
    let l = s.thick_light;
    let arrows = ["→", "↘", "↓", "↙", "←", "↖", "↑", "↗"];
    // (the arrow points to where the light is)
    let k = ((l.azimuth / 45.0).round() as usize) % 8;
    let chips: [(&str, String); 3] = [
        ("canvas/thick/dry", "Dry the paint".into()),
        ("canvas/thick/light", format!("Light from {}", arrows[k])),
        (
            "canvas/thick/strength",
            format!("Light {} %", (l.strength * 100.0).round()),
        ),
    ];
    let h = 34.0;
    let lead = f.lay_out("Oils", &Style::body(12.0, subtle()).weight(700), None);
    let laid: Vec<_> = chips
        .iter()
        .map(|(_, text)| f.lay_out(text, &Style::body(12.0, t.ink).weight(600), None))
        .collect();
    let w = 12.0 + lead.width + 8.0 + laid.iter().map(|l| l.width + 24.0).sum::<f32>() + 4.0;
    let bar = Rect::new(x, y, w, h);
    kit::glass(f, bar, h / 2.0);
    s.canvas_ui.push(bar);
    f.put_text(&lead, x + 12.0, y + (h - lead.height) / 2.0);
    let mut cx = x + 12.0 + lead.width + 8.0;
    for ((name, _), lt) in chips.iter().zip(&laid) {
        let r = Rect::new(cx, y + 4.0, lt.width + 20.0, h - 8.0);
        let res = f.interact(id(name), r);
        f.put(
            Quad::rect(
                r.x,
                r.y,
                r.w,
                r.h,
                if res.hovered { tablist() } else { t.card },
            )
            .radius(r.h / 2.0),
        );
        f.put_text(lt, r.x + 10.0, r.y + (r.h - lt.height) / 2.0);
        if res.clicked {
            let act = match *name {
                "canvas/thick/dry" => im::DRY.to_string(),
                "canvas/thick/light" => {
                    format!(
                        "{}{} {} {}",
                        im::LIGHT,
                        (l.azimuth + 45.0) % 360.0,
                        l.elevation,
                        l.strength
                    )
                }
                _ => {
                    let next = match (l.strength * 10.0).round() as i32 {
                        8 => 1.0,
                        10 => 0.5,
                        _ => 0.8,
                    };
                    format!("{}{} {} {next}", im::LIGHT, l.azimuth, l.elevation)
                }
            };
            s.actions.push(Action::Other(act));
        }
        if res.hovered {
            let tip = match *name {
                "canvas/thick/dry" => {
                    "The paint dries: new strokes lie over it instead of mixing in"
                }
                "canvas/thick/light" => "Where the light comes from (click: turn it)",
                _ => "How strongly the light shows the paint's ridges (click: 50, 80, 100 %)",
            };
            f.tooltip(id(name), tip, r);
        }
        cx += r.w + 4.0;
    }
}

/// The pixel grid (pixel art, zoomed in to its setting or more): a line between every two
/// canvas pixels in view.
fn pixel_grid(f: &mut Frame, card: Rect, s: &State) {
    let v = s.view;
    let p = &s.pixel;
    if !p.on || p.grid_from <= 0.0 || v.zoom < p.grid_from {
        return;
    }
    let inner = card.inset(12.0);
    // the canvas pixels in view
    let corners = [
        v.to_doc(inner, inner.x, inner.y),
        v.to_doc(inner, inner.right(), inner.y),
        v.to_doc(inner, inner.x, inner.bottom()),
        v.to_doc(inner, inner.right(), inner.bottom()),
    ];
    let (dw, dh) = (v.doc_w as f32, v.doc_h as f32);
    let x0 = corners
        .iter()
        .map(|c| c.0)
        .fold(f32::MAX, f32::min)
        .floor()
        .max(0.0);
    let x1 = corners
        .iter()
        .map(|c| c.0)
        .fold(f32::MIN, f32::max)
        .ceil()
        .min(dw);
    let y0 = corners
        .iter()
        .map(|c| c.1)
        .fold(f32::MAX, f32::min)
        .floor()
        .max(0.0);
    let y1 = corners
        .iter()
        .map(|c| c.1)
        .fold(f32::MIN, f32::max)
        .ceil()
        .min(dh);
    if x1 - x0 > 600.0 || y1 - y0 > 600.0 {
        return;
    }
    let ink = [0.0, 0.0, 0.0, 0.16];
    let mark = f.here();
    let mut x = x0;
    while x <= x1 {
        f.put(Quad::segment(
            v.to_screen(inner, x, y0),
            v.to_screen(inner, x, y1),
            1.0,
            ink,
        ));
        x += 1.0;
    }
    let mut y = y0;
    while y <= y1 {
        f.put(Quad::segment(
            v.to_screen(inner, x0, y),
            v.to_screen(inner, x1, y),
            1.0,
            ink,
        ));
        y += 1.0;
    }
    f.clip_from(mark, inner);
}

/// The canvas menu's colour-blindness preview (its choices: `colour::vision::Vision`'s
/// labels).
pub const COLOUR_BLIND: &str = "Colour-blind view";

/// The Symmetry submenu's last choice: radial with any number of copies (Guides settings).
pub const RADIAL_CUSTOM: &str = "Radial: custom count…";

/// Radial symmetry's copies offered in the canvas menu.
pub(crate) const RADIAL_COPIES: [u32; 8] = [3, 4, 5, 6, 8, 12, 16, 24];

/// Rotate view's choices: how far (degrees, clockwise; none: straight again).
pub(crate) const ROTATIONS: [(&str, Option<f32>); 8] = [
    ("15° right", Some(15.0)),
    ("15° left", Some(-15.0)),
    ("45° right", Some(45.0)),
    ("45° left", Some(-45.0)),
    ("90° right", Some(90.0)),
    ("90° left", Some(-90.0)),
    ("180°", Some(180.0)),
    ("Straighten", None),
];

/// The canvas menu's sketchbook items (the bar over the page is gone: the view's own
/// controls work it).
pub const SKETCH_FIT: &str = "Fit all";
pub const SKETCH_FRAME: &str = "Frame part of the page…";

/// In a sketchbook, the view's items work its endless page: Fit fits everything drawn,
/// Actual size is 100 %, zoom in and out about the middle. The engine's `Sketch: …`.
fn sketch_view_item(s: &mut State, item: &str) -> bool {
    if !s.sketch.on {
        return false;
    }
    let act = match item {
        "Reset view" | "Fit to window" | SKETCH_FIT => "Sketch: fit",
        "Actual size" => "Sketch: 100",
        "Zoom in" => "Sketch: in",
        "Zoom out" => "Sketch: out",
        SKETCH_FRAME => "Sketch: frame",
        _ => return false,
    };
    s.actions.push(crate::state::Action::Other(act.into()));
    true
}

/// The view's menu items and keys. Returns whether `item` was one.
pub fn view_item(s: &mut State, card: Rect, item: &str) -> bool {
    if sketch_view_item(s, item) {
        return true;
    }
    let c = (card.x + card.w / 2.0, card.y + card.h / 2.0);
    let card = card.inset(12.0);
    match item {
        "Reset view" | "Fit to window" => s.view.reset(card),
        "Actual size" => s.view.set_zoom(card, 1.0),
        "Flip view" => s.view.flip_view(card),
        crate::shell::header::REFERENCE_SHOWN => crate::shell::refs::toggle(s),
        // how the canvas looks for checking light and dark (only on screen)
        "Grayscale view" => s.look.grey = !s.look.grey,
        "Notan view" => s.look.next_notan(),
        "Notan view › Off" => s.look.notan = 0,
        "Notan view › 2 tones" => s.look.notan = 2,
        "Notan view › 3 tones" => s.look.notan = 3,
        x if x.starts_with("Rotate view › ") => {
            let t = &x["Rotate view › ".len()..];
            match ROTATIONS.iter().find(|r| r.0 == t) {
                // (Straighten: upright again)
                Some((_, None)) => {
                    let a = s.view.angle;
                    let back = if a > std::f32::consts::PI {
                        std::f32::consts::TAU - a
                    } else {
                        -a
                    };
                    s.view.rotate_about(card, c, back);
                }
                Some((_, Some(deg))) => s.view.rotate_about(card, c, deg.to_radians()),
                None => return false,
            }
        }
        "Squint view" => s.look.squint = !s.look.squint,
        x if x.starts_with(COLOUR_BLIND) && x[COLOUR_BLIND.len()..].starts_with(" › ") => {
            let t = &x[COLOUR_BLIND.len() + " › ".len()..];
            match colour::vision::Vision::ALL.iter().find(|v| v.label() == t) {
                Some(v) => s.look.vision = *v,
                None => return false,
            }
        }
        COLOUR_BLIND => {
            // (the item itself: off, or back to the most common kind)
            use colour::vision::Vision;
            s.look.vision = if s.look.vision == Vision::Normal {
                Vision::Deuteranopia
            } else {
                Vision::Normal
            };
        }
        crate::shell::artboards_ui::ITEM => s.artboards_ui = true,
        crate::shell::paint3d_ui::ITEM => s.paint3d.open = true,
        crate::shell::mannequin_ui::ITEM => {
            s.mannequin.open = true;
            s.mannequin.guide = None;
        }

        x if x.starts_with(crate::shell::engine::artboards::SHOW) => {
            let i = x[crate::shell::engine::artboards::SHOW.len()..].parse::<usize>();
            let Some(a) = i.ok().and_then(|i| s.artboards.get(i)) else {
                return true;
            };
            let (x, y, w, h) = (a.x as f32, a.y as f32, a.w as f32, a.h as f32);
            s.view.show_part(card, x, y, w, h);
        }
        "Zoom in" | "Zoom out" => {
            let k = if item == "Zoom in" { 1.25 } else { 0.8 };
            if s.settings.smooth_zoom {
                s.view.zoom_glide(card, c, k);
            } else {
                s.view.zoom_at(card, c, k);
            }
        }
        "Rotate view" | "Rotate right" => s.view.rotate_about(card, c, 15f32.to_radians()),
        "Rotate left" => s.view.rotate_about(card, c, -15f32.to_radians()),
        "Straighten view" => {
            let a = s.view.angle;
            let back = if a > std::f32::consts::PI {
                std::f32::consts::TAU - a
            } else {
                -a
            };
            s.view.rotate_about(card, c, back);
        }
        _ => return false,
    }
    true
}

// ---- the brush's outline ----

/// Whether the pointer at `at` (logical) shows the brush's outline over the canvas.
/// A tool's icon in the atlas, for its cursor: dark over a light halo (each its place and
/// side in device pixels).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CursorIcon {
    pub tool: Option<Tool>,
    pub icon: Option<([f32; 4], u32)>,
    pub halo: Option<([f32; 4], u32)>,
}

/// The tool's cursor icon and the hand's (Space held), made each pass.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CursorIcons {
    pub tool: CursorIcon,
    pub hand: CursorIcon,
}

/// The size a tool's icon is drawn at as the pointer (logical px).
pub const CURSOR_ICON: f32 = 24.0;

/// What the pointer looks like over the canvas with each tool: the painting tools show
/// the brush's outline, the Hand an open hand, and the rest **are** their tool: its icon is
/// the pointer, placed so the part that acts (the eyedropper's tip) is under the pointer, or
/// centred on it with a fine dot where it acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolCursor {
    Outline,
    Hand,
    Crosshair,
}

pub fn tool_cursor(t: Tool) -> ToolCursor {
    match t {
        Tool::Brush | Tool::Eraser | Tool::Smudge | Tool::Clone => ToolCursor::Outline,
        Tool::Hand => ToolCursor::Hand,
        _ => ToolCursor::Crosshair,
    }
}

fn cursor_icon(f: &mut Frame, t: Tool) -> CursorIcon {
    let path = crate::shell::tools::tool_info(t).2;
    CursorIcon {
        tool: Some(t),
        icon: f.icon_uv(path, CURSOR_ICON, 2.2),
        halo: f.icon_uv(path, CURSOR_ICON, 5.5),
    }
}

/// The tool's and the hand's icons put in the atlas for this pass's cursor.
pub fn prepare_cursor(f: &mut Frame, s: &mut State) {
    let tool = if tool_cursor(s.tool) == ToolCursor::Outline {
        CursorIcon::default()
    } else {
        cursor_icon(f, s.tool)
    };
    let hand = cursor_icon(f, Tool::Hand);
    s.cursor_icons = CursorIcons { tool, hand };
}

/// Whether the pointer at `at` shows a tool's own cursor (not the system's arrow): over the
/// canvas, in a workspace that draws, with the start page away.
pub fn wants_tool_cursor(s: &State, card: Rect, at: Option<(f32, f32)>) -> bool {
    at.is_some_and(|(x, y)| card.contains(x, y))
        && s.workspace != Workspace::Review
        && !s.home.shown
}

/// A tool's cursor that isn't the brush's outline (logical px; device px at `scale`): the
/// open hand centred on the pointer, or a fine crosshair at it with the tool's icon up and
/// to the right; and the icon alone beside an outline (Smudge, Clone).
pub fn tool_cursor_quads(
    s: &State,
    card: Rect,
    at: Option<(f32, f32)>,
    hand: bool,
    scale: f32,
) -> Vec<Quad> {
    let Some((cx, cy)) = at else {
        return Vec::new();
    };
    if !wants_tool_cursor(s, card, at) {
        return Vec::new();
    }
    let look = if hand {
        ToolCursor::Hand
    } else {
        tool_cursor(s.tool)
    };
    let icons = if hand {
        s.cursor_icons.hand
    } else {
        s.cursor_icons.tool
    };
    let dark = [0.09, 0.09, 0.1, 0.92];
    let light = [1.0, 1.0, 1.0, 0.95];
    let mut out = Vec::new();
    let icon_at = |out: &mut Vec<Quad>, x: f32, y: f32| {
        for (part, col) in [(icons.halo, light), (icons.icon, dark)] {
            if let Some((uv, px)) = part {
                // (on whole device pixels, so the icon stays sharp)
                let k = scale.max(0.01);
                let side = px as f32 / k;
                let (x, y) = ((x * k).round() / k, (y * k).round() / k);
                out.push(Quad::glyph(x, y, side, side, uv, col));
            }
        }
    };
    match look {
        ToolCursor::Outline => {}
        ToolCursor::Hand => icon_at(&mut out, cx - CURSOR_ICON / 2.0, cy - CURSOR_ICON / 2.0),
        ToolCursor::Crosshair => {
            // the tool itself is the pointer: its working point on the pointer
            let (hx, hy) = hot_spot(s.tool);
            icon_at(&mut out, cx - hx * CURSOR_ICON, cy - hy * CURSOR_ICON);
            // (centred tools: a fine dot shows exactly where they act)
            if (hx, hy) == (0.5, 0.5) {
                out.push(Quad::rect(cx - 2.0, cy - 2.0, 4.0, 4.0, light).radius(2.0));
                out.push(Quad::rect(cx - 1.0, cy - 1.0, 2.0, 2.0, dark).radius(1.0));
            }
        }
    }
    let clip = [card.x, card.y, card.right(), card.bottom()];
    out.into_iter()
        .map(|q| q.clip(clip).scaled(scale))
        .collect()
}

/// Where a tool's icon acts, as a fraction of the icon (its working point goes under the
/// pointer): the eyedropper's tip; the rest act at their middle.
pub fn hot_spot(t: Tool) -> (f32, f32) {
    match t {
        Tool::Eyedropper => (0.1, 0.9),
        _ => (0.5, 0.5),
    }
}

pub fn wants_cursor(s: &State, card: Rect, at: Option<(f32, f32)>) -> bool {
    at.is_some_and(|(x, y)| card.contains(x, y))
        && crate::shell::engine::Engine::paints(s)
        && s.workspace != Workspace::Review
        && !s.home.shown
}

/// Whether (x, y) on screen is over the paper, however it's moved, turned or flipped (true
/// while its size isn't known yet).
pub fn on_paper(s: &State, card: Rect, x: f32, y: f32) -> bool {
    let (w, h) = s.tooling.guides_for;
    if w == 0 || h == 0 {
        return true;
    }
    let (px, py) = s.view.to_doc(card, x, y);
    (0.0..w as f32).contains(&px) && (0.0..h as f32).contains(&py)
}

/// Where the brush's outline may show: the paper as it is on screen (its corners' box,
/// turned or not), inside the canvas's card. A big brush's ring held near the paper's edge
/// no longer spreads over the interface round it (#1169: an eraser's ring over the brush
/// name and the toolbar at the top left).
fn outline_clip(s: &State, card: Rect) -> [f32; 4] {
    let (w, h) = s.tooling.guides_for;
    if w == 0 || h == 0 {
        return [card.x, card.y, card.right(), card.bottom()];
    }
    let pts = [
        (0.0, 0.0),
        (w as f32, 0.0),
        (0.0, h as f32),
        (w as f32, h as f32),
    ]
    .map(|(x, y)| s.view.to_screen(card, x, y));
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (x, y) in pts {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    [
        x0.max(card.x),
        y0.max(card.y),
        x1.min(card.right()),
        y1.min(card.bottom()),
    ]
}

/// `clip` cut back from the controls drawn over the paper (`ui`: the brush's name, the
/// chips…), for a ring of radius `r` at `at`: a control above the pointer that the ring
/// reaches under cuts its top there; one to its left, its left. The ring never shows over
/// them (#1169).
fn clear_of_controls(mut clip: [f32; 4], ui: &[Rect], at: (f32, f32), r: f32) -> [f32; 4] {
    let (cx, cy) = at;
    for u in ui {
        let across = u.x < cx + r && u.right() > cx - r;
        let down = u.y < cy + r && u.bottom() > cy - r;
        // (only one the ring reaches)
        if u.bottom() <= cy && u.bottom() > cy - r && across {
            clip[1] = clip[1].max(u.bottom());
        } else if u.right() <= cx && u.right() > cx - r && down {
            clip[0] = clip[0].max(u.right());
        }
    }
    clip
}

/// The brush's outline at `at` (logical): its size on screen and shape (a ring, dark
/// outside and light in, with a dot at its middle), a crosshair or a dot as Settings says,
/// kept inside the card; none while a stroke is drawn unless Settings keeps it. In device
/// pixels (`scale`), drawn over the interface in the frame that has the newest input, so it
/// keeps up with the pen at no cost to it.
pub fn cursor_quads(
    s: &State,
    card: Rect,
    at: Option<(f32, f32)>,
    stroking: bool,
    hidden: bool,
    scale: f32,
) -> Vec<Quad> {
    use crate::settings::Cursor;
    let Some((cx, cy)) = at else {
        return Vec::new();
    };
    if hidden || !wants_cursor(s, card, at) || (stroking && !s.settings.cursor_while_painting) {
        return Vec::new();
    }
    // (the radius the brush paints at, as the current app's outline: `PaintBrush::radius`)
    // (as it paints: Settings' largest, and following the zoom when Settings says)
    let painted = crate::shell::engine::brushes::diameter(
        s.paint_brush(),
        crate::shell::engine::tools::paint_scale(s),
    );
    // hovering with a pen: the size the next dab paints at, at the pressure it's been
    // drawing with lately (S18-T21)
    let hover = s.tooling.hovering && s.settings.pen_pressure;
    let at_pressure = if hover {
        crate::shell::engine::brushes::pressure_size(s.paint_brush(), s.tooling.usual_pressure)
    } else {
        1.0
    };
    let r = painted / 2.0 * s.view.zoom * at_pressure;
    let small = r < 3.0;
    let look = match s.settings.cursor {
        Cursor::Outline if small => {
            if s.settings.crosshair_when_small {
                Cursor::Crosshair
            } else {
                Cursor::Dot
            }
        }
        c => c,
    };
    let clip = clear_of_controls(outline_clip(s, card), &s.canvas_ui, (cx, cy), r);
    let dark = [0.09, 0.09, 0.1, 0.7];
    let light = [1.0, 1.0, 1.0, 0.9];
    let mut out = Vec::new();
    let ring = |r: f32, w: f32, c: [f32; 4]| {
        Quad::rect(cx - r, cy - r, 2.0 * r, 2.0 * r, [0.0; 4])
            .radius(r)
            .border(w, c)
    };
    // (the dab to come, filled faintly with the colour, under its outline: a round tip)
    if hover
        && look == Cursor::Outline
        && matches!(
            crate::shell::engine::brushes::tip_shape(s.paint_brush()),
            crate::shell::engine::brushes::TipShape::Round
        )
        && s.tool != crate::state::Tool::Eraser
    {
        let [cr, cg, cb, _] = s.colour;
        out.push(Quad::rect(cx - r, cy - r, 2.0 * r, 2.0 * r, [cr, cg, cb, 0.35]).radius(r));
    }
    match look {
        Cursor::Outline => {
            // (a ring at most as big as the card can show)
            let r = r.min(card.w.max(card.h) * 2.0);
            // the tip's real shape (S18-T17): a flat tip's ellipse, a picture tip's outline,
            // turned as it paints (its own angle, the view's turn); a round one a ring
            use crate::shell::engine::brushes::{TipShape, tip_shape};
            let turn = s.view.angle * if s.view.flip { -1.0 } else { 1.0 };
            let shape: Option<Vec<(f32, f32)>> = match tip_shape(s.paint_brush()) {
                TipShape::Round => None,
                TipShape::Ellipse { ratio, angle } => {
                    // (a flat tip turns with the pen's twist too)
                    let a = (angle + s.tooling.twist).to_radians() + turn;
                    let (c, sn) = (a.cos(), a.sin());
                    Some(
                        (0..=48)
                            .map(|k| {
                                let t = k as f32 / 48.0 * std::f32::consts::TAU;
                                let (u, v) = (r * t.cos(), r / ratio * t.sin());
                                (cx + u * c - v * sn, cy + u * sn + v * c)
                            })
                            .collect(),
                    )
                }
                TipShape::Outline(o) => {
                    let (c, sn) = (turn.cos(), turn.sin());
                    let mut v: Vec<(f32, f32)> = o
                        .iter()
                        .map(|p| (cx + r * (p.0 * c - p.1 * sn), cy + r * (p.0 * sn + p.1 * c)))
                        .collect();
                    v.extend(v.first().copied());
                    Some(v)
                }
            };
            match shape {
                Some(line) => {
                    // (as small squares along it: dark under, light over)
                    for (w, col) in [(3.0f32, dark), (1.4, light)] {
                        for seg in line.windows(2) {
                            let (a, b) = (seg[0], seg[1]);
                            let l = (b.0 - a.0).hypot(b.1 - a.1);
                            let n = (l / 1.2).ceil().max(1.0) as usize;
                            for k in 0..n {
                                let u = k as f32 / n as f32;
                                let (x, y) = (a.0 + (b.0 - a.0) * u, a.1 + (b.1 - a.1) * u);
                                out.push(Quad::rect(x - w / 2.0, y - w / 2.0, w, w, col));
                            }
                        }
                    }
                }
                None => {
                    out.push(ring(r + 1.0, 2.0, dark));
                    out.push(ring(r, 1.0, light));
                }
            }
            out.push(ring(1.5, 1.5, dark));
        }
        Cursor::Crosshair => {
            let (g, l) = (3.0, 10.0);
            for (x, y, w, h) in [
                (cx - l, cy - 0.5, l - g, 1.0),
                (cx + g, cy - 0.5, l - g, 1.0),
                (cx - 0.5, cy - l, 1.0, l - g),
                (cx - 0.5, cy + g, 1.0, l - g),
            ] {
                out.push(Quad::rect(x - 1.0, y - 1.0, w + 2.0, h + 2.0, dark));
                out.push(Quad::rect(x, y, w, h, light));
            }
        }
        Cursor::Dot => {
            out.push(ring(2.5, 2.5, light));
            out.push(ring(1.5, 1.5, dark));
        }
    }
    out.into_iter()
        .map(|q| q.clip(clip).scaled(scale))
        .collect()
}

/// Stroke preview (S19-T18): a thin line from where the steadied stroke has got to
/// (`trail.0`, document pixels) to the pen (`trail.1`), the way the line will go, so strong
/// steadying doesn't feel slow. Dark under light, faint, kept inside the card; device
/// pixels (`scale`), drawn with the newest input like the brush's outline.
pub fn steady_preview_quads(
    s: &State,
    card: Rect,
    trail: Option<((f32, f32), (f32, f32))>,
    scale: f32,
) -> Vec<Quad> {
    let Some((tip, pen)) = trail else {
        return Vec::new();
    };
    let a = s.view.to_screen(card, tip.0, tip.1);
    let b = s.view.to_screen(card, pen.0, pen.1);
    let l = (b.0 - a.0).hypot(b.1 - a.1);
    if l < 1.0 {
        return Vec::new();
    }
    let clip = [card.x, card.y, card.right(), card.bottom()];
    let [cr, cg, cb, _] = s.colour;
    let mut out = Vec::new();
    // (as small squares along it, as a turned tip's outline is: dark under, the brush's
    // colour over, a light dot where the pen is)
    let n = (l / 1.0).ceil().max(1.0) as usize;
    for (w, col) in [(2.6f32, [0.09, 0.09, 0.1, 0.35]), (1.2, [cr, cg, cb, 0.75])] {
        for k in 0..=n {
            let u = k as f32 / n as f32;
            let (x, y) = (a.0 + (b.0 - a.0) * u, a.1 + (b.1 - a.1) * u);
            out.push(Quad::rect(x - w / 2.0, y - w / 2.0, w, w, col));
        }
    }
    out.into_iter()
        .map(|q| q.clip(clip).scaled(scale))
        .collect()
}

/// The pen held still at a stroke's end (#1128): a ring of dots round the tip, filling in
/// the accent colour as the hold goes on; it snaps to its shape when the ring is full.
/// `hold`: where it rests (document px) and how far along (0–1), [`Engine::shape_hold_ring`].
pub fn hold_ring_quads(
    s: &State,
    card: Rect,
    hold: Option<((f32, f32), f32)>,
    scale: f32,
) -> Vec<Quad> {
    let Some((at, k)) = hold else {
        return Vec::new();
    };
    let (cx, cy) = s.view.to_screen(card, at.0, at.1);
    let t = krayumi_ui::theme::current();
    let clip = [card.x, card.y, card.right(), card.bottom()];
    const DOTS: usize = 24;
    let r = 20.0;
    let lit = (k * DOTS as f32).round() as usize;
    let mut out = Vec::new();
    for i in 0..DOTS {
        // (from the top, clockwise)
        let a = i as f32 / DOTS as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
        let (d, col) = if i < lit {
            (4.0, t.coral)
        } else {
            (3.0, [0.09, 0.09, 0.1, 0.25])
        };
        out.push(Quad::rect(x - d / 2.0, y - d / 2.0, d, d, col).radius(d / 2.0));
    }
    out.into_iter()
        .map(|q| q.clip(clip).scaled(scale))
        .collect()
}

/// The line drawn ahead of the pen (#962): round dabs in the brush's colour from where the
/// stroke has painted to where the pen will likely be (document px, with the last dab's
/// radius), on screen at `scale`. Drawn with the newest input, under the brush's outline;
/// gone the next frame, when the real stroke has got there.
pub fn predicted_tail_quads(
    s: &State,
    card: Rect,
    tail: Option<crate::shell::engine::Tail>,
    scale: f32,
) -> Vec<Quad> {
    let Some((from, to, radius)) = tail else {
        return Vec::new();
    };
    let a = s.view.to_screen(card, from.0, from.1);
    let b = s.view.to_screen(card, to.0, to.1);
    let r = (radius * s.view.zoom).max(0.5);
    let l = (b.0 - a.0).hypot(b.1 - a.1);
    // (too short to see; too long a guess is left out, not drawn wrong)
    if l < 1.0 || l > 160.0 {
        return Vec::new();
    }
    let clip = [card.x, card.y, card.right(), card.bottom()];
    let [cr, cg, cb, _] = s.colour;
    // (a dab every third of the radius, from just past the stroke's end)
    let step = (r / 3.0).max(0.5);
    let n = (l / step).ceil().max(1.0) as usize;
    (1..=n)
        .map(|k| {
            let u = k as f32 / n as f32;
            let (x, y) = (a.0 + (b.0 - a.0) * u, a.1 + (b.1 - a.1) * u);
            Quad::rect(x - r, y - r, 2.0 * r, 2.0 * r, [cr, cg, cb, 1.0])
                .radius(r)
                .clip(clip)
                .scaled(scale)
        })
        .collect()
}

/// The loupe while a colour is picked (S18-T28), centred on the pointer `at` (logical):
/// the pixels round it magnified in the middle, the picked one outlined, and round them a
/// band, its top half the colour picked and its bottom half the colour painted with until
/// now. In device pixels (`scale`), drawn with the newest input like the brush's outline.
pub fn loupe_quads(s: &State, at: Option<(f32, f32)>, scale: f32) -> Vec<Quad> {
    use crate::shell::engine::tools::LOUPE_CELLS;
    let (Some((cx, cy)), Some(l)) = (at, s.tooling.loupe.as_ref()) else {
        return Vec::new();
    };
    // (above and to the side of the pointer, so the pen's tip doesn't hide it)
    let (outer, inner) = (62.0f32, 44.0f32);
    let (cx, cy) = (cx, cy - outer - 18.0);
    let mut out = Vec::new();
    let disc = |r: f32, c: [f32; 4]| Quad::rect(cx - r, cy - r, 2.0 * r, 2.0 * r, c).radius(r);
    out.push(disc(outer + 1.5, [0.09, 0.09, 0.1, 0.55]).shadow(10.0));
    let big = 4096.0;
    out.push(disc(outer, l.new).clip([cx - big, cy - big, cx + big, cy]));
    out.push(disc(outer, l.old).clip([cx - big, cy, cx + big, cy + big]));
    out.push(disc(inner + 1.5, [1.0, 1.0, 1.0, 0.95]));
    // the pixels, each a square, kept inside the inner circle
    let n = LOUPE_CELLS;
    let cell = 2.0 * inner / (n as f32 - 1.0);
    let half = n as i32 / 2;
    for (i, px) in l.cells.iter().enumerate() {
        let (dx, dy) = ((i % n) as i32 - half, (i / n) as i32 - half);
        let (x, y) = (cx + dx as f32 * cell, cy + dy as f32 * cell);
        let far = (dx as f32).hypot(dy as f32) * cell;
        if far > inner - cell * 0.3 {
            continue;
        }
        let c = [
            px[0] as f32 / 255.0,
            px[1] as f32 / 255.0,
            px[2] as f32 / 255.0,
            1.0,
        ];
        out.push(Quad::rect(x - cell / 2.0, y - cell / 2.0, cell, cell, c));
    }
    // the picked pixel, outlined dark and light
    let m = cell / 2.0;
    out.push(
        Quad::rect(cx - m - 1.5, cy - m - 1.5, cell + 3.0, cell + 3.0, [0.0; 4])
            .border(1.5, [0.09, 0.09, 0.1, 0.9]),
    );
    out.push(Quad::rect(cx - m, cy - m, cell, cell, [0.0; 4]).border(1.0, [1.0, 1.0, 1.0, 0.95]));
    // the band's edges
    out.push(disc(outer, [0.0; 4]).border(1.5, [1.0, 1.0, 1.0, 0.9]));
    out.into_iter().map(|q| q.scaled(scale)).collect()
}

/// A selection tool is in hand (its +/− badge shows by the pointer).
pub fn selecting(s: &State) -> bool {
    matches!(s.tool, Tool::Select | Tool::Lasso | Tool::Wand)
}

/// Where the canvas's own labels and pop-ups go: `card`, or in the canvas-first interface
/// the part of it clear of the corners' controls.
pub fn labels_room(card: Rect) -> Rect {
    crate::shell::corners::clear_of(card)
}

/// Review's Comment button, left of the corner chip (`chip_x`): on, the drawing takes clicks
/// as places for notes (C toggles it too).
fn comment_button(f: &mut Frame, card: Rect, chip_x: f32, s: &mut State) {
    let t = f.theme();
    let on = s.panel.commenting;
    let label = if on { "Commenting" } else { "Comment" };
    let l = f.lay_out(
        label,
        &Style::body(13.0, if on { t.on_ink } else { label_ink() }).weight(600),
        None,
    );
    let (w, h) = (l.width + 28.0 + 18.0, l.height + 16.0);
    let r = Rect::new(chip_x - 8.0 - w, card.y + 14.0, w, h);
    s.canvas_ui.push(r);
    let res = f.interact(id("canvas/comment"), r);
    kit::glass(f, r, h / 2.0);
    // (on: lit in ink over the glass)
    let fill = match (on, res.hovered) {
        (true, _) => t.ink,
        (false, true) => krayumi_ui::theme::alpha(t.ink, 0.06),
        (false, false) => [0.0; 4],
    };
    f.put(Quad::rect(r.x, r.y, r.w, r.h, fill).radius(h / 2.0));
    // a speech bubble, then the word
    let (bx, by) = (r.x + 12.0, r.y + h / 2.0 - 7.0);
    let c = if on { t.on_ink } else { label_ink() };
    f.put(
        Quad::rect(bx, by, 14.0, 12.0, [0.0; 4])
            .radius(5.0)
            .border(1.8, c),
    );
    f.put(Quad::rect(bx + 2.0, by + 10.0, 4.0, 4.0, c).radius(1.0));
    f.put_text(&l, bx + 14.0 + 8.0, r.y + (h - l.height) / 2.0);
    let key = !f.typing() && f.take_plain_key("c");
    if res.clicked || key {
        s.panel.commenting = !on;
        s.panel.comment_at = None;
    }
    if res.hovered {
        f.tooltip(
            id("canvas/comment"),
            if on {
                "Click the drawing where the note goes (C or this button: stop)"
            } else {
                "Comment: click where on the drawing the note goes (C)"
            },
            r,
        );
    }
}

/// Comment mode: a click on the drawing picks the note's place, and a small card there
/// takes its text (Post or Enter leaves it on this frame; Cancel or Escape doesn't).
fn comment_here(f: &mut Frame, card: Rect, s: &mut State, area: Option<krayumi_ui::ui::Response>) {
    let Some(area) = area.filter(|_| s.panel.commenting) else {
        return;
    };
    let t = f.theme();
    // the hint while no place is picked
    if s.panel.comment_at.is_none() {
        let l = f.lay_out(
            "Click where the note goes",
            &Style::body(13.0, t.on_ink).weight(600),
            None,
        );
        let (w, h) = (l.width + 28.0, l.height + 14.0);
        let r = Rect::new(card.x + (card.w - w) / 2.0, card.bottom() - 16.0 - h, w, h);
        f.put(Quad::rect(r.x, r.y, r.w, r.h, t.ink).radius(h / 2.0));
        f.put_text(&l, r.x + 14.0, r.y + 7.0);
    }
    // a click on the drawing (not on a button, a pin or the open card): the place
    let p = f.pointer();
    let open_card = s
        .panel
        .comment_at
        .map(|at| note_card_rect(card, s.view.to_screen(card, at.0, at.1)));
    let free = card.contains(p.x, p.y)
        && !s.canvas_ui.iter().any(|r| r.contains(p.x, p.y))
        && !open_card.is_some_and(|r| r.contains(p.x, p.y));
    if area.clicked && free {
        s.panel.comment_at = Some(s.view.to_doc(card, p.x, p.y));
        s.panel.comment_draft.clear();
        f.focus("canvas/comment-text", 0);
    }
    let Some((dx, dy)) = s.panel.comment_at else {
        return;
    };
    // a marker on the place, the card beside it (kept inside the drawing's card)
    let (sx, sy) = s.view.to_screen(card, dx, dy);
    f.put(
        Quad::rect(sx - 6.0, sy - 6.0, 12.0, 12.0, t.coral)
            .radius(6.0)
            .border(2.0, t.card),
    );
    let r = note_card_rect(card, (sx, sy));
    let w = r.w;
    s.canvas_ui.push(r);
    kit::glass(f, r, kit::POPOVER_RADIUS);
    let mut draft = std::mem::take(&mut s.panel.comment_draft);
    f.row_in(
        Rect::new(r.x + 16.0, r.y + 16.0, w - 32.0, t.control_height),
        0.0,
        |f| {
            f.text_field(
                "canvas/comment-text",
                &mut draft,
                "Say what to change",
                w - 32.0,
            );
        },
    );
    let by = r.y + 16.0 + t.control_height + 8.0;
    let bw = 76.0;
    let post_r = Rect::new(r.right() - 16.0 - bw, by, bw, 30.0);
    let cancel_r = Rect::new(post_r.x - 8.0 - bw, by, bw, 30.0);
    let post = small_button(f, "canvas/comment-post", post_r, "Post", true)
        || (f.has_focus("canvas/comment-text") && f.take_key("Return", false));
    let cancel = small_button(f, "canvas/comment-cancel", cancel_r, "Cancel", false)
        || f.escape_pressed()
        || (!f.typing() && f.take_key("Escape", false));
    // this frame's, or the whole project's
    let whole_r = Rect::new(r.x + 16.0, by, 128.0, 30.0);
    let whole = s.notes_ui.whole;
    if small_button(
        f,
        "canvas/comment-whole",
        whole_r,
        if whole {
            "✓ Every frame"
        } else {
            "Every frame"
        },
        false,
    ) {
        s.notes_ui.whole = !whole;
    }
    if post && !draft.trim().is_empty() {
        let n = crate::shell::notes_ui::new_note(s, &draft, s.frame, Some((dx, dy)), whole);
        crate::shell::notes_ui::add(s, n);
        s.notes_ui.whole = false;
        s.panel.note = Some(s.notes.len() - 1);
        s.actions.push(Action::Other("Post note".into()));
        s.panel.comment_at = None;
        draft.clear();
        f.unfocus();
    } else if cancel {
        s.panel.comment_at = None;
        draft.clear();
        f.unfocus();
    }
    s.panel.comment_draft = draft;
}

/// Where the note card for a place on screen (`at`) goes: beside it, kept inside the card.
fn note_card_rect(card: Rect, (sx, sy): (f32, f32)) -> Rect {
    let (w, h) = (340.0, 114.0);
    let x = (sx + 14.0).min(card.right() - w - 8.0).max(card.x + 8.0);
    let y = (sy - 10.0).min(card.bottom() - h - 8.0).max(card.y + 8.0);
    Rect::new(x, y, w, h)
}

/// A small rounded button: dark when it's the main one.
fn small_button(f: &mut Frame, name: &str, r: Rect, text: &str, main: bool) -> bool {
    let t = f.theme();
    let res = f.interact(id(name), r);
    let (fill, ink) = if main {
        (t.ink, t.on_ink)
    } else {
        (paper(), label_ink())
    };
    let fill = if res.hovered {
        mix_card(fill, t.line)
    } else {
        fill
    };
    f.put(Quad::rect(r.x, r.y, r.w, r.h, fill).radius(10.0));
    let l = f.lay_out(text, &Style::body(13.0, ink).weight(600), None);
    f.put_text(
        &l,
        r.x + (r.w - l.width) / 2.0,
        r.y + (r.h - l.height) / 2.0,
    );
    res.clicked
}

fn mix_card(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[0] * 0.8 + b[0] * 0.2,
        a[1] * 0.8 + b[1] * 0.2,
        a[2] * 0.8 + b[2] * 0.2,
        a[3],
    ]
}

fn label_ink() -> [f32; 4] {
    label()
}

/// The selection tools' badge by the pointer: + while Shift adds to the selection, − while
/// Alt takes away, two rings while both keep only where they meet (or the mode the
/// settings say, when it isn't New). None for other tools, or off the canvas.
pub fn select_badge_quads(
    s: &State,
    card: Rect,
    at: Option<(f32, f32)>,
    (shift, alt): (bool, bool),
    hidden: bool,
    scale: f32,
) -> Vec<Quad> {
    let Some((px, py)) = at else {
        return Vec::new();
    };
    if hidden
        || !card.contains(px, py)
        || !selecting(s)
        || s.workspace == Workspace::Review
        || s.home.shown
    {
        return Vec::new();
    }
    let op = match (shift, alt) {
        (true, true) => 3,
        (true, false) => 1,
        (false, true) => 2,
        _ => s.tooling.select_mode.min(3),
    };
    if op == 0 {
        return Vec::new();
    }
    // a dark disc with a light rim, down and right of the pointer
    let (r, cx, cy) = (8.0, px + 18.0, py + 18.0);
    let dark = [0.09, 0.09, 0.1, 0.92];
    let light = [1.0, 1.0, 1.0, 0.95];
    let mut out = vec![
        Quad::rect(
            cx - r - 1.5,
            cy - r - 1.5,
            2.0 * r + 3.0,
            2.0 * r + 3.0,
            light,
        )
        .radius(r + 1.5),
        Quad::rect(cx - r, cy - r, 2.0 * r, 2.0 * r, dark).radius(r),
    ];
    let (l, w) = (4.5, 1.8);
    match op {
        1 => {
            out.push(Quad::rect(cx - l, cy - w / 2.0, 2.0 * l, w, light));
            out.push(Quad::rect(cx - w / 2.0, cy - l, w, 2.0 * l, light));
        }
        2 => out.push(Quad::rect(cx - l, cy - w / 2.0, 2.0 * l, w, light)),
        _ => {
            for dx in [-2.0, 2.0] {
                out.push(
                    Quad::rect(cx + dx - 3.5, cy - 3.5, 7.0, 7.0, [0.0; 4])
                        .radius(3.5)
                        .border(1.4, light),
                );
            }
        }
    }
    let clip = [card.x, card.y, card.right(), card.bottom()];
    out.into_iter()
        .map(|q| q.clip(clip).scaled(scale))
        .collect()
}

/// After a colour drop: Spread (how far the colour goes: it fills again as it moves),
/// Continue filling (presses fill with it), Done; while continuing, a note with Done.
fn drop_card(f: &mut Frame, card: Rect, s: &mut State) {
    use krayumi_ui::ui::Kind;
    let t = f.theme();
    if let Some((c, _)) = s.tooling.drop_continue {
        let r = Rect::new(
            card.x + (card.w - 300.0) / 2.0,
            card.bottom() - 70.0,
            300.0,
            52.0,
        );
        f.overlay(|f| {
            f.block(r);
            kit::glass(f, r, r.h / 2.0);
            f.put(Quad::rect(r.x + 12.0, r.y + 12.0, 28.0, 28.0, c).radius(14.0));
            let l = f.lay_out("Tap to fill", &Style::body(13.0, t.ink).weight(600), None);
            f.put_text(&l, r.x + 50.0, r.y + (r.h - l.height) / 2.0);
            f.row_in(
                Rect::new(r.right() - 96.0, r.y + 4.0, 88.0, 44.0),
                0.0,
                |f| {
                    if f.button("canvas/drop-done", "Done", Kind::Secondary)
                        .clicked
                    {
                        s.actions.push(Action::Other("Colour drop: done".into()));
                    }
                },
            );
        });
        return;
    }
    let Some(d) = s.tooling.dropped else {
        return;
    };
    let (sx, sy) = s.view.to_screen(card.inset(12.0), d.at.0, d.at.1);
    let (w, h) = (260.0, 148.0);
    let r = Rect::new(
        (sx - w / 2.0).clamp(card.x + 8.0, card.right() - w - 8.0),
        (sy + 18.0).clamp(card.y + 8.0, card.bottom() - h - 8.0),
        w,
        h,
    );
    // (while the slider is dragged, the spread it shows; the colour fills again when it's let
    // go: a refill at 4K takes a few tenths of a second)
    let mut tol = s.tooling.drop_spread.unwrap_or(d.tol);
    let mut held = false;
    let mut act = None;
    f.overlay(|f| {
        f.block(r);
        kit::glass(f, r, kit::POPOVER_RADIUS);
        f.column_in(r.inset(16.0), 8.0, |f| {
            let l = f.lay_out(
                &format!("Spread {}%", (tol * 100.0).round()),
                &Style::body(13.0, t.ink).weight(600),
                None,
            );
            let row = f.alloc(0.0, l.height);
            f.put_text(&l, row.x, row.y);
            held = f
                .slider("canvas/drop-spread", &mut tol, 0.0, 0.6, w - 32.0)
                .held;
            f.row(44.0, |f| {
                if f.button("canvas/drop-continue", "Continue filling", Kind::Secondary)
                    .clicked
                {
                    act = Some("Colour drop: continue");
                }
                if f.button("canvas/drop-ok", "✓", Kind::Primary).clicked {
                    act = Some("Colour drop: done");
                }
            });
        });
    });
    if held {
        s.tooling.drop_spread = Some(tol);
    } else {
        s.tooling.drop_spread = None;
        if (tol - d.tol).abs() > 1e-3 {
            let tol = (tol / 0.02).round() * 0.02;
            s.actions
                .push(Action::Other(format!("Colour drop: spread {tol}")));
        }
    }
    if let Some(a) = act {
        s.actions.push(Action::Other(a.into()));
    }
}

/// Painting on a text (or line) layer asked first: make it plain pixels? (the current app's)
fn rasterize_card(f: &mut Frame, card: Rect, s: &mut State) {
    use krayumi_ui::ui::Kind;
    let Some(id) = s.tooling.rasterize_ask else {
        return;
    };
    let lines = s
        .sheet
        .tracks
        .iter()
        .position(|t| t.layer == id)
        .and_then(|i| s.layers.get(i))
        .is_some_and(|l| l.lines);
    let t = f.theme();
    let w = 440.0;
    let h = kit::card_h(f, "window/Rasterize", 220.0);
    let r = Rect::new(card.x + (card.w - w) / 2.0, card.y + 80.0, w, h);
    let text = if lines {
        "This is a vector layer. Painting on it with this tool turns it into pixels: its lines can't be picked and changed any more."
    } else {
        "This is a text layer. Painting on it turns it into pixels: its text can't be changed any more."
    };
    let yes = if lines {
        "Convert to pixels"
    } else {
        "Rasterize"
    };
    let mut act = None;
    if kit::card(f, "window/Rasterize", r, yes, |f| {
        kit::text(f, text, 13.0, t.ink, 500);
        match kit::footer(
            f,
            &[
                ("canvas/rasterize-no", "Cancel", Kind::Secondary),
                ("canvas/rasterize-yes", yes, Kind::Primary),
            ],
        ) {
            Some(0) => act = Some("Rasterize: no"),
            Some(_) => act = Some("Rasterize: yes"),
            None => {}
        }
    }) {
        act = Some("Rasterize: no");
    }
    if let Some(a) = act {
        s.actions.push(Action::Other(a.into()));
    }
}

/// Frames coming in: how many so far, and Stop (what came is kept).
fn import_card(f: &mut Frame, card: Rect, s: &mut State) {
    use krayumi_ui::ui::Kind;
    let Some(n) = s.frames_in else {
        return;
    };
    let t = f.theme();
    let r = Rect::new(
        card.x + (card.w - 320.0) / 2.0,
        card.bottom() - 70.0,
        320.0,
        52.0,
    );
    let mut stop = false;
    f.overlay(|f| {
        f.block(r);
        kit::glass(f, r, r.h / 2.0);
        let l = f.lay_out(
            &format!("Importing frame {}…", n.max(1)),
            &Style::body(13.0, t.ink).weight(600),
            None,
        );
        f.put_text(&l, r.x + 20.0, r.y + (r.h - l.height) / 2.0);
        f.row_in(
            Rect::new(r.right() - 96.0, r.y + 4.0, 88.0, 44.0),
            0.0,
            |f| {
                stop = f
                    .button("canvas/import-stop", "Stop", Kind::Secondary)
                    .clicked;
            },
        );
    });
    if stop {
        s.actions.push(Action::File(
            crate::shell::engine::files::IMPORT_STOP.into(),
        ));
    }
}

#[cfg(test)]
mod cursor_tests {
    /// #1123: the desk's grid dots stay 24–48 screen px apart at any zoom, move with the
    /// view, and none falls outside the card.
    #[test]
    fn the_desk_grid_keeps_its_spacing_and_moves_with_the_view() {
        let card = Rect::new(0.0, 0.0, 1200.0, 800.0);
        let inner = card.inset(12.0);
        for zoom in [0.05, 0.3, 1.0, 3.7, 16.0] {
            // (the page well off to the side: the dots are the desk's, not the page's)
            let v = crate::shell::view::View {
                zoom,
                doc_w: 100,
                doc_h: 100,
                pan: (100_000.0, 0.0),
                ..Default::default()
            };
            let dots = desk_grid_quads(&v, inner, card);
            assert!(!dots.is_empty(), "dots at zoom {zoom}");
            let xs: Vec<f32> = dots.iter().map(|q| q.rect_xywh()[0]).collect();
            let mut gaps: Vec<f32> = xs
                .windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .filter(|g| *g > 0.5 && *g < 200.0)
                .collect();
            gaps.sort_by(f32::total_cmp);
            let gap = gaps[0];
            assert!(
                (23.9..=48.1).contains(&gap),
                "zoom {zoom}: dots {gap} px apart"
            );
            for q in &dots {
                let r = q.rect_xywh();
                assert!(
                    r[0] >= card.x
                        && r[1] >= card.y
                        && r[0] <= card.right()
                        && r[1] <= card.bottom()
                );
            }
        }
        // panned: the dots move with it
        let base = crate::shell::view::View {
            doc_w: 100,
            doc_h: 100,
            pan: (100_000.0, 0.0),
            ..Default::default()
        };
        let a = desk_grid_quads(&base, inner, card);
        let moved = crate::shell::view::View {
            pan: (100_010.0, 0.0),
            ..base
        };
        let b = desk_grid_quads(&moved, inner, card);
        assert_ne!(
            a[0].rect_xywh(),
            b[0].rect_xywh(),
            "the grid pans with the canvas"
        );
        // the page in the middle of the card: no dot over it
        let centred = crate::shell::view::View {
            doc_w: 400,
            doc_h: 300,
            ..Default::default()
        };
        let page = Rect::new(
            inner.x + inner.w / 2.0 - 200.0,
            inner.y + inner.h / 2.0 - 150.0,
            400.0,
            300.0,
        );
        for q in desk_grid_quads(&centred, inner, card) {
            let r = q.rect_xywh();
            let c = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
            assert!(
                !page.inset(2.0).contains(c.0, c.1),
                "a dot on the page at {c:?}"
            );
        }
    }

    use super::*;

    /// #1169: a big brush's outline is kept to the paper on screen: held near the paper's
    /// top left, its ring doesn't spread over the interface round the paper (the brush's
    /// name, the toolbar).
    #[test]
    fn the_brush_outline_keeps_to_the_paper() {
        let mut s = State::demo();
        s.tooling.guides_for = (1000, 800);
        let card = Rect::new(0.0, 0.0, 1600.0, 1000.0);
        s.view.reset(card);
        s.view.set_zoom(card, 0.5);
        let (px, py) = s.view.to_screen(card, 0.0, 0.0);
        let (qx, qy) = s.view.to_screen(card, 1000.0, 800.0);
        assert!(
            px > 100.0 && py > 100.0,
            "the paper inset in the card: {px},{py}"
        );
        let c = outline_clip(&s, card);
        assert!((c[0] - px).abs() < 0.5 && (c[1] - py).abs() < 0.5, "{c:?}");
        assert!((c[2] - qx).abs() < 0.5 && (c[3] - qy).abs() < 0.5, "{c:?}");
        // nothing known of the paper yet: the card
        s.tooling.guides_for = (0, 0);
        assert_eq!(outline_clip(&s, card), [0.0, 0.0, 1600.0, 1000.0]);
        // the brush's name over the paper's top left: a big ring held under it is cut at
        // its foot; one far off to the right isn't
        let pill = Rect::new(110.0, 90.0, 200.0, 44.0);
        let paper = [100.0, 100.0, 1500.0, 900.0];
        let c = clear_of_controls(paper, &[pill], (260.0, 160.0), 70.0);
        assert_eq!(c[1], 134.0, "cut at the name's foot: {c:?}");
        let c = clear_of_controls(paper, &[pill], (900.0, 160.0), 70.0);
        assert_eq!(c, paper, "far from it: as the paper");
        // a control to the left of the pointer, beside it: its right edge
        let c = clear_of_controls(
            paper,
            &[Rect::new(100.0, 400.0, 60.0, 200.0)],
            (190.0, 500.0),
            70.0,
        );
        assert_eq!(c[0], 160.0);
    }

    /// Every tool shows something of its own over the canvas: an outline (the painting
    /// tools), or a crosshair with its icon, or the hand; nothing over the Review workspace
    /// or off the canvas.
    #[test]
    fn every_tool_has_its_own_pointer() {
        let card = Rect::new(0.0, 0.0, 400.0, 300.0);
        let at = Some((200.0, 150.0));
        for t in crate::shell::tools::ALL_TOOLS {
            let mut s = State::demo();
            s.workspace = Workspace::Draw;
            s.home.shown = false;
            s.tool = t;
            // (the icons as a pass would have put them in the atlas)
            let icon = CursorIcon {
                tool: Some(t),
                icon: Some(([0.0, 0.0, 0.1, 0.1], 18)),
                halo: Some(([0.1, 0.0, 0.2, 0.1], 18)),
            };
            s.cursor_icons = CursorIcons {
                tool: icon,
                hand: icon,
            };
            let own = tool_cursor_quads(&s, card, at, false, 1.0);
            match tool_cursor(t) {
                ToolCursor::Outline => assert!(own.is_empty(), "{t:?}"),
                ToolCursor::Crosshair => {
                    assert!(own.len() >= 2, "{t:?}: the tool's icon as the pointer");
                }
                ToolCursor::Hand => {
                    assert_eq!(own.len(), 2, "{t:?}: its icon on its halo")
                }
            }
            // Space: the hand, whatever the tool
            assert_eq!(tool_cursor_quads(&s, card, at, true, 1.0).len(), 2, "{t:?}");
            // off the canvas, or in Review: the system's arrow
            assert!(tool_cursor_quads(&s, card, Some((500.0, 10.0)), false, 1.0).is_empty());
            s.workspace = Workspace::Review;
            assert!(tool_cursor_quads(&s, card, at, true, 1.0).is_empty());
        }
        // the painting tools keep the brush's outline
        assert_eq!(tool_cursor(Tool::Brush), ToolCursor::Outline);
        assert_eq!(tool_cursor(Tool::Fill), ToolCursor::Crosshair);
        assert_eq!(tool_cursor(Tool::Hand), ToolCursor::Hand);
    }

    /// Off the paper the system's arrow shows; on it, moved, zoomed and turned, the brush's.
    #[test]
    fn the_paper_is_known_however_its_turned() {
        let mut s = State::demo();
        let card = Rect::new(0.0, 0.0, 1000.0, 800.0);
        s.tooling.guides_for = (400, 200);
        for angle in [0.0f32, 0.6, 3.0] {
            for flip in [false, true] {
                (s.view.angle, s.view.flip, s.view.zoom) = (angle, flip, 0.8);
                let on = |x: f32, y: f32| {
                    let (sx, sy) = s.view.to_screen(card, x, y);
                    on_paper(&s, card, sx, sy)
                };
                assert!(on(200.0, 100.0) && on(4.0, 4.0) && on(396.0, 196.0));
                assert!(!on(-6.0, 100.0) && !on(200.0, 206.0) && !on(410.0, -9.0));
            }
        }
        s.tooling.guides_for = (0, 0);
        assert!(on_paper(&s, card, 1.0, 1.0), "its size not known yet");
    }
}
