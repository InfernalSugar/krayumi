// The interface's one shader: every shape, glyph and picture is a quad.
//   kind 0: a rounded rectangle (fill, border, soft shadow), its edges smoothed by distance
//   kind 1: a glyph mask from the atlas (its alpha), in the fill colour
//   kind 2: a colour picture from the atlas (premultiplied), faded by the fill's alpha
//   kind 3: a rounded rectangle filled with a gradient from `fill` to `border_color`,
//           along the direction in uv.xy (1, 0: left to right; 0, 1: top to bottom)
//   kind 4: the canvas, through a map from frame pixels to canvas pixels (uv: a b c d;
//           border_color: tx ty, then the canvas's size), `fill` outside it; params.y = 1
//           shows canvas pixels as squares; params.z = 1 shows the second picture (2 + a:
//           it at opacity a). The pictures are straight RGBA. params.y's other bits are
//           how it looks (only how it shows): bits 1–2 grey (1), notan in 2 tones (2) or
//           3 (3); bit 3 squint (blurred); bits 4–6 a colour-blindness preview (1–6:
//           protanopia, deuteranopia, tritanopia, then their weaker "-anomaly" forms;
//           `colour::vision`'s matrices); bit 7 colour cycling (pixel art: a colour of the
//           cycle shows as the one `cycle_shift` further on); for the canvas or the second picture (the
//           pixels being moved, so they look as the canvas does)
//   kind 5: as kind 4 through a projective map (a distorted or warped piece of the second
//           picture): canvas = (a·x + b·y + tx, c·x + d·y + ty) / (g·x + h·y + i), with
//           g h i in clip.xyz (it isn't clipped), and only canvas pixels inside fill's
//           (x0, y0, x1, y1) shown (nothing outside: a warp's cells meet edge to edge);
//           params.y the flags as kind 4's
//   kind 6: a line from (uv.x, uv.y) to (uv.z, uv.w), params.x wide, in the fill colour,
//           its edges smoothed (the quad covers its bounds)
//   kind 7: the canvas with a reference video multiplied into it, as on a light table (the
//           paper takes the video; paint as dark as it is stays so): the canvas through
//           kind 4's map (uv, border_color), the video a picture in the atlas (fill: its
//           u0 v0 u1 v1) fitted inside the canvas, centred; params.x its opacity, params.y
//           the flags as kind 4's, params.z its tint (RGB8 packed; negative: the video's
//           own colours; -2: a light map, see below). Only the video's part of the canvas is
//           drawn. A light map (Guides › Light sources) is multiplied in the same way, but
//           its colour is how much light falls there, halved (mid grey: as it is; up to
//           twice as bright), and only where its alpha is.
//   kind 8: the canvas on a paper look, only on screen: kind 4's map (uv, border_color),
//           the paper's colour and grain multiplied in (see-through parts show the paper);
//           params.x the paper (1 cold-press, 2 toned grey, 3 kraft, 4 manga with a light
//           grid), params.y the flags as kind 4's. Only the canvas's part is drawn.
//   kind 9: a rounded rectangle filled with a pattern from `fill` to `border_color`
//           (uv.x: 1 a wooden desk, 2 a cutting mat, 3 slate), in its own pixels
//   kind 10: a frosted panel (#1151): a rounded rectangle (params.x its radius) showing the
//           canvas behind it blurred over about params.y frame pixels, under `fill` (its
//           tint, premultiplied); params.z how much of it shows (its fade); the canvas's
//           map as kind 4's (uv, border_color: the renderer copies it from the canvas quad)
// Colours are premultiplied; blending is "over".

// How much of the drawing a frosted panel lets through (the rest of what shows through is
// the panel's own colour), #1167.
const FROST_SHOW: f32 = 0.35;

struct Push {
    screen: vec2<f32>,
    // pixel art's colour cycling: how many colours (0: none), how far round they've gone,
    // and the colours themselves (RGB8 packed in a u32 each, 4 to a vec4)
    cycle_n: u32,
    cycle_shift: u32,
    cycle: array<vec4<u32>, 6>,
    // a Display P3 screen (#398): 1 = what's drawn is turned from sRGB into P3 numbers
    // (the interface), and the canvas's pictures are P3 already (left as they are)
    out_p3: u32,
    canvas_p3: u32,
    pad0: u32,
    pad1: u32,
}
var<immediate> pc: Push; // (Vulkan push constants)

@group(0) @binding(0) var atlas: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var canvas: texture_2d<f32>;
@group(0) @binding(3) var second: texture_2d<f32>;

struct Quad {
    @location(0) rect: vec4<f32>,         // x, y, w, h (pixels)
    @location(1) fill: vec4<f32>,         // premultiplied
    @location(2) border_color: vec4<f32>, // premultiplied
    @location(3) uv: vec4<f32>,           // atlas u0, v0, u1, v1
    @location(4) params: vec4<f32>,       // radius, border width, shadow blur, kind
    @location(5) clip: vec4<f32>,         // x0, y0, x1, y1 (pixels)
}

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) half_size: vec2<f32>,
    @location(2) fill: vec4<f32>,
    @location(3) border_color: vec4<f32>,
    @location(4) uv: vec2<f32>,
    @location(5) params: vec4<f32>,
    @location(6) px: vec2<f32>,
    @location(7) clip: vec4<f32>,
    @location(8) uv_dir: vec2<f32>,
    @location(9) map: vec4<f32>,
    @location(10) map_t: vec4<f32>,
}

@vertex
fn vs(@builtin(vertex_index) vi: u32, q: Quad) -> Out {
    let corner = vec2<f32>(f32(vi & 1u), f32((vi >> 1u) & 1u));
    // a shadow reaches beyond its rectangle
    let pad = select(0.0, q.params.z * 2.0, q.params.w == 0.0);
    let p = q.rect.xy - vec2<f32>(pad) + corner * (q.rect.zw + vec2<f32>(2.0 * pad));
    var o: Out;
    // (WGSL's clip space has y up, as WebGPU's; naga turns it into Vulkan's)
    o.pos = vec4<f32>(p.x / pc.screen.x * 2.0 - 1.0, 1.0 - p.y / pc.screen.y * 2.0, 0.0, 1.0);
    o.local = p - q.rect.xy - q.rect.zw * 0.5;
    o.half_size = q.rect.zw * 0.5;
    o.fill = q.fill;
    o.border_color = q.border_color;
    o.uv = mix(q.uv.xy, q.uv.zw, corner);
    o.params = q.params;
    o.px = p;
    o.clip = q.clip;
    o.uv_dir = q.uv.xy;
    o.map = q.uv;
    o.map_t = q.border_color;
    return o;
}

// distance to a rounded box (negative inside)
fn round_box(p: vec2<f32>, half_size: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - half_size + vec2<f32>(r);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// The canvas in grey (1: its lightness, the one the Color and Luminosity blend modes keep,
// so colour laid over greys with a Color layer looks the same here: S14-T19), or in 2 or 3
// flat tones of it (2, 3: notan; the current app's 0 1 and 0 0.55 1).
fn looked(rgb: vec3<f32>, look: u32) -> vec3<f32> {
    let v = dot(rgb, vec3<f32>(0.3, 0.59, 0.11));
    if (look == 2u) {
        return vec3<f32>(select(0.0, 1.0, v >= 0.5));
    }
    if (look == 3u) {
        return vec3<f32>(select(select(0.0, 0.55, v >= 1.0 / 3.0), 1.0, v >= 2.0 / 3.0));
    }
    return vec3<f32>(v);
}

// sRGB's tone curve, both ways (the canvas's pictures are encoded numbers)
fn to_light(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}
fn to_encoded(l: vec3<f32>) -> vec3<f32> {
    let c = clamp(l, vec3<f32>(0.0), vec3<f32>(1.0));
    return select(1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - vec3<f32>(0.055), c * 12.92, c <= vec3<f32>(0.0031308));
}

// How colour-blind eyes see `rgb` (Machado et al. 2009, in light; `colour::vision`):
// 1–3 protanopia, deuteranopia, tritanopia; 4–6 protanomaly, deuteranomaly, tritanomaly
// (severity 0.6). WGSL's mat3x3 takes columns: each matrix below is the rows' transpose.
fn seen_by(rgb: vec3<f32>, kind: u32) -> vec3<f32> {
    var m: mat3x3<f32>;
    switch kind {
        case 1u: { m = mat3x3<f32>(0.152286, 0.114503, -0.003882, 1.052583, 0.786281, -0.048116, -0.204868, 0.099216, 1.051998); }
        case 2u: { m = mat3x3<f32>(0.367322, 0.280085, -0.011820, 0.860646, 0.672501, 0.042940, -0.227968, 0.047413, 0.968881); }
        case 3u: { m = mat3x3<f32>(1.255528, -0.078411, 0.004733, -0.076749, 0.930809, 0.691367, -0.178779, 0.147602, 0.303900); }
        case 4u: { m = mat3x3<f32>(0.385450, 0.100526, -0.007442, 0.769005, 0.829802, -0.022190, -0.154455, 0.069673, 1.029632); }
        case 5u: { m = mat3x3<f32>(0.547494, 0.181692, -0.010410, 0.607765, 0.781742, 0.027275, -0.155259, 0.036566, 0.983136); }
        case 6u: { m = mat3x3<f32>(1.104996, -0.032137, 0.001336, -0.046633, 0.971635, 0.317922, -0.058363, 0.060503, 0.680742); }
        default: { return rgb; }
    }
    return to_encoded(m * to_light(rgb));
}

fn cycle_colour(k: u32) -> vec3<f32> {
    let v = pc.cycle[k / 4u][k % 4u];
    return vec3<f32>(f32(v & 255u), f32((v >> 8u) & 255u), f32((v >> 16u) & 255u)) / 255.0;
}

// Colour cycling: a colour of the cycle (to within a level) shows as the one `cycle_shift`
// further round; any other as it is.
fn cycled(rgb: vec3<f32>) -> vec3<f32> {
    let n = min(pc.cycle_n, 24u);
    for (var k = 0u; k < n; k = k + 1u) {
        let d = abs(cycle_colour(k) - rgb);
        if (max(d.r, max(d.g, d.b)) < 1.5 / 255.0) {
            return cycle_colour((k + pc.cycle_shift) % n);
        }
    }
    return rgb;
}

// The canvas as it's asked to look: colour cycling (`flags` bit 7), a colour-blindness
// preview (bits 4–6), then grey or notan (bits 1–2).
fn shown(t: vec4<f32>, flags: u32) -> vec4<f32> {
    var c = t.rgb;
    if ((flags & 128u) != 0u && pc.cycle_n > 1u) {
        c = cycled(c);
    }
    var rgb = seen_by(c, (flags >> 4u) & 7u);
    let look = (flags >> 1u) & 3u;
    if (look != 0u) {
        rgb = looked(rgb, look);
    }
    return vec4<f32>(rgb, t.a);
}

// The picture `tex` at `c` (its pixels) blurred over about `r` of its pixels: a middle tap
// and two rings, weighted as a Gaussian, mixed premultiplied (see-through parts don't
// darken). Each tap is `looked` first (look 0: as it is), as the current app's CSS filter
// list makes it grey or notan, then blurs it (`flags`: as [`shown`]'s).
fn squinted(tex: texture_2d<f32>, c: vec2<f32>, size: vec2<f32>, r: f32, flags: u32) -> vec4<f32> {
    var sum = vec4<f32>(0.0);
    var weight = 0.0;
    for (var ring = 0; ring < 3; ring = ring + 1) {
        let n = select(select(12, 8, ring == 1), 1, ring == 0);
        let rr = f32(ring) * r;
        let w = exp(-f32(ring * ring) * 0.5);
        for (var k = 0; k < n; k = k + 1) {
            let a = f32(k) / f32(n) * 6.2831853 + f32(ring) * 0.39;
            let p = c + vec2<f32>(cos(a), sin(a)) * rr;
            var t = textureSampleLevel(tex, samp, clamp(p, vec2<f32>(0.0), size) / size, 0.0);
            t = shown(t, flags);
            sum = sum + vec4<f32>(t.rgb * t.a, t.a) * w;
            weight = weight + w;
        }
    }
    let m = sum / weight;
    if (m.a <= 0.0) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(m.rgb / m.a, m.a);
}

// sRGB's colours as Display P3's (both on sRGB's tone curve): premultiplied in and out,
// through light (crates/colour's matrix, rows transposed as WGSL's columns)
fn srgb_to_p3(c: vec4<f32>) -> vec4<f32> {
    if (c.a <= 0.0) {
        return c;
    }
    let m = mat3x3<f32>(
        0.8224621, 0.0331941, 0.0170827,
        0.1775380, 0.9668058, 0.0723974,
        0.0000000, 0.0000000, 0.9105199,
    );
    let l = m * to_light(clamp(c.rgb / c.a, vec3<f32>(0.0), vec3<f32>(1.0)));
    return vec4<f32>(to_encoded(l) * c.a, c.a);
}

// ── paper and patterns (kinds 8, 9): value noise ─────────────────────────────────────

fn hash2(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    q = q + dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash2(i);
    let b = hash2(i + vec2<f32>(1.0, 0.0));
    let c = hash2(i + vec2<f32>(0.0, 1.0));
    let d = hash2(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// four octaves, 0–1
fn fbm(p: vec2<f32>) -> f32 {
    var v = 0.0;
    var a = 0.5;
    var q = p;
    for (var k = 0; k < 4; k = k + 1) {
        v = v + a * vnoise(q);
        q = q * 2.03 + vec2<f32>(17.1, 9.2);
        a = a * 0.5;
    }
    return v / 0.9375;
}

// how much of a line `w` pixels wide at `d` (pixels from its middle) covers this pixel
fn line_cover(d: f32, w: f32) -> f32 {
    return clamp(w * 0.5 + 0.5 - d, 0.0, 1.0);
}

// A paper's colour at canvas pixel `c` (the canvas `size`), seen at `k` canvas pixels a
// screen pixel: its grain fades where it would be finer than the screen shows.
fn paper_at(c: vec2<f32>, size: vec2<f32>, look: u32, k: f32) -> vec3<f32> {
    let fine = 1.0 - smoothstep(1.0, 4.0, k);
    var out = vec3<f32>(1.0);
    switch look {
        case 1u: {
            // cold-press: warm white, its tooth in two sizes
            let g = fbm(c / 3.0) * 0.6 + fbm(c / 14.0) * 0.4;
            out = vec3<f32>(0.985, 0.975, 0.95) * (1.0 - 0.09 * (g - 0.5) * fine);
        }
        case 2u: {
            // toned grey: a mid grey sheet, a light tooth
            let g = fbm(c / 2.5);
            out = vec3<f32>(0.80, 0.80, 0.78) * (1.0 - 0.06 * (g - 0.5) * fine);
        }
        case 3u: {
            // kraft: brown, long fibres and specks
            let fibre = fbm(vec2<f32>(c.x / 18.0, c.y / 2.5));
            let speck = step(0.985, hash2(floor(c / 2.0))) * fine;
            let base = vec3<f32>(0.79, 0.66, 0.49) * (1.0 - 0.12 * (fibre - 0.5) * fine);
            out = base * (1.0 - 0.25 * speck);
        }
        case 4u: {
            // manga paper: white, a light blue grid (a fine one, every fifth line stronger)
            let cell = max(size.x, size.y) / 48.0;
            let g = c / cell;
            let d = abs(fract(g + 0.5) - 0.5) * cell / max(k, 0.0001);
            let major = abs(fract(g / 5.0 + 0.5) - 0.5) * cell * 5.0 / max(k, 0.0001);
            // (the fine lines fade out when they'd crowd the screen)
            let fine_shows = smoothstep(4.0, 10.0, cell / max(k, 0.0001));
            let minor_a = max(line_cover(d.x, 1.0), line_cover(d.y, 1.0)) * 0.35 * fine_shows;
            let major_a = max(line_cover(major.x, 1.2), line_cover(major.y, 1.2)) * 0.6;
            let blue = vec3<f32>(0.70, 0.84, 1.0);
            out = mix(vec3<f32>(1.0), blue, max(minor_a, major_a));
        }
        default: {
            out = vec3<f32>(1.0);
        }
    }
    return out;
}

// A pattern behind the page at `p` (its own pixels): `a` and `b` its colours (straight).
fn pattern_at(p: vec2<f32>, kind: u32, a: vec3<f32>, b: vec3<f32>) -> vec3<f32> {
    var out = a;
    switch kind {
        case 1u: {
            // a wooden desk: planks 140 px tall, their grain running along, seams between
            let plank = floor(p.y / 140.0);
            let q = vec2<f32>(p.x + plank * 517.0, p.y);
            let warp = fbm(vec2<f32>(q.x * 0.004, q.y * 0.02)) * 8.0;
            let rings = 0.5 + 0.5 * sin(q.y * 0.18 + warp + fbm(q * vec2<f32>(0.002, 0.03)) * 4.0);
            let streak = fbm(vec2<f32>(q.x * 0.01, q.y * 0.3));
            let tone = hash2(vec2<f32>(plank, 3.0)) * 0.25;
            var c = mix(a, b, clamp(rings * 0.55 + streak * 0.3 + tone, 0.0, 1.0));
            let seam = line_cover(abs(fract(p.y / 140.0 + 0.5) - 0.5) * 140.0, 1.5);
            c = mix(c, b * 0.6, seam * 0.8);
            out = c;
        }
        case 2u: {
            // a cutting mat: lines every 20 px, stronger every 100
            let d = abs(fract(p / 20.0 + 0.5) - 0.5) * 20.0;
            let m = abs(fract(p / 100.0 + 0.5) - 0.5) * 100.0;
            let fine = max(line_cover(d.x, 1.0), line_cover(d.y, 1.0)) * 0.25;
            let big = max(line_cover(m.x, 1.5), line_cover(m.y, 1.5)) * 0.55;
            let mottle = (fbm(p / 40.0) - 0.5) * 0.04;
            out = mix(a + mottle, b, max(fine, big));
        }
        case 3u: {
            // slate: dark stone, mottled, faint layers
            let m = fbm(p / 90.0) * 0.7 + fbm(vec2<f32>(p.x / 400.0, p.y / 25.0)) * 0.3;
            let grit = (hash2(floor(p)) - 0.5) * 0.03;
            out = mix(a, b, clamp(m, 0.0, 1.0)) + grit;
        }
        default: {
            out = a;
        }
    }
    return out;
}

@fragment
fn fs(i: Out) -> @location(0) vec4<f32> {
    let c = shade(i);
    // a Display P3 screen: the interface's sRGB colours in P3 numbers (they look the
    // same); the canvas's own pictures (kinds 4, 5, 7) already are
    let kind = i.params.w;
    let canvas = kind == 4.0 || kind == 5.0 || kind == 7.0 || kind == 8.0 || kind == 10.0;
    if (pc.out_p3 == 1u && !(canvas && pc.canvas_p3 == 1u)) {
        return srgb_to_p3(c);
    }
    return c;
}

fn shade(i: Out) -> vec4<f32> {
    let kind = i.params.w;
    if (kind == 5.0) {
        let q = i.clip.x * i.px.x + i.clip.y * i.px.y + i.clip.z;
        if (q <= 0.0) {
            discard;
        }
        let c = vec2<f32>(
            i.map.x * i.px.x + i.map.y * i.px.y + i.map_t.x,
            i.map.z * i.px.x + i.map.w * i.px.y + i.map_t.y,
        ) / q;
        let b = i.fill;
        if (c.x < b.x || c.y < b.y || c.x >= b.z || c.y >= b.w) {
            discard;
        }
        let size = i.map_t.zw;
        // params.y: the flags as kind 4's
        let flags = u32(i.params.y + 0.5);
        var t: vec4<f32>;
        if ((flags & 8u) != 0u) {
            // squint: about 6 frame pixels, in its pixels where this one is
            let dx = vec2<f32>(i.map.x - c.x * i.clip.x, i.map.z - c.y * i.clip.x) / q;
            t = squinted(second, c, size, 6.0 * length(dx), flags);
        } else {
            if ((flags & 1u) == 1u) {
                t = textureLoad(second, vec2<i32>(floor(c)), 0);
            } else {
                t = textureSampleLevel(second, samp, c / size, 0.0);
            }
            t = shown(t, flags);
        }
        return vec4<f32>(t.rgb * t.a, t.a);
    }
    if (i.px.x < i.clip.x || i.px.y < i.clip.y || i.px.x >= i.clip.z || i.px.y >= i.clip.w) {
        discard;
    }
    if (kind == 6.0) {
        let a = i.map.xy;
        let ab = i.map.zw - a;
        let t = clamp(dot(i.px - a, ab) / max(dot(ab, ab), 0.0001), 0.0, 1.0);
        let d = length(i.px - a - ab * t) - i.params.x * 0.5;
        return i.fill * clamp(0.5 - d, 0.0, 1.0);
    }
    if (kind == 4.0) {
        let size = i.map_t.zw;
        let c = vec2<f32>(
            i.map.x * i.px.x + i.map.y * i.px.y + i.map_t.x,
            i.map.z * i.px.x + i.map.w * i.px.y + i.map_t.y,
        );
        // its rounded corners (params.x)
        let cover = clamp(0.5 - round_box(i.local, i.half_size, min(i.params.x, min(i.half_size.x, i.half_size.y))), 0.0, 1.0);
        if (c.x < 0.0 || c.y < 0.0 || c.x >= size.x || c.y >= size.y) {
            return i.fill * cover;
        }
        var t: vec4<f32>;
        // (the second picture faded: params.z = 2 + its opacity)
        let fade = select(1.0, clamp(i.params.z - 2.0, 0.0, 1.0), i.params.z >= 2.0);
        let flags = u32(i.params.y + 0.5);
        let sharp = (flags & 1u) == 1u;
        if ((flags & 8u) != 0u) {
            // squint: blurred (about 6 frame pixels), so only the big shapes show
            let r = 6.0 * length(vec2<f32>(i.map.x, i.map.z));
            if (i.params.z >= 1.0) {
                t = squinted(second, c, size, r, flags);
            } else {
                t = squinted(canvas, c, size, r, flags);
            }
        } else {
            if (i.params.z >= 1.0) {
                if (sharp) {
                    t = textureLoad(second, vec2<i32>(floor(c)), 0);
                } else {
                    t = textureSampleLevel(second, samp, c / size, 0.0);
                }
            } else if (sharp) {
                t = textureLoad(canvas, vec2<i32>(floor(c)), 0);
            } else {
                t = textureSampleLevel(canvas, samp, c / size, 0.0);
            }
            t = shown(t, flags);
        }
        return vec4<f32>(t.rgb * t.a, t.a) * cover * fade;
    }
    if (kind == 7.0) {
        let size = i.map_t.zw;
        let c = vec2<f32>(
            i.map.x * i.px.x + i.map.y * i.px.y + i.map_t.x,
            i.map.z * i.px.x + i.map.w * i.px.y + i.map_t.y,
        );
        // the video fitted inside the canvas, centred (its size from its place in the atlas)
        let auv = i.fill;
        let vsz = (auv.zw - auv.xy) * vec2<f32>(textureDimensions(atlas));
        let k = min(size.x / max(vsz.x, 1.0), size.y / max(vsz.y, 1.0));
        let fitted = vsz * k;
        let o = (size - fitted) * 0.5;
        let f = (c - o) / fitted;
        if (f.x < 0.0 || f.y < 0.0 || f.x >= 1.0 || f.y >= 1.0) {
            discard;
        }
        let flags = u32(i.params.y + 0.5);
        var t: vec4<f32>;
        if ((flags & 1u) == 1u) {
            t = textureLoad(canvas, vec2<i32>(floor(c)), 0);
        } else {
            t = textureSampleLevel(canvas, samp, c / size, 0.0);
        }
        let v4 = textureSampleLevel(atlas, samp, mix(auv.xy, auv.zw, f), 0.0);
        let v = v4.rgb;
        let op = clamp(i.params.x, 0.0, 1.0);
        var by: vec3<f32>;
        if (i.params.z < -1.5) {
            // a light map (premultiplied): twice its colour where it applies, else as it is
            by = vec3<f32>(1.0 - v4.a) + 2.0 * v;
        } else if (i.params.z < 0.0) {
            by = v;
        } else {
            let p = u32(i.params.z + 0.5);
            let tint = vec3<f32>(f32((p >> 16u) & 255u), f32((p >> 8u) & 255u), f32(p & 255u)) / 255.0;
            let lum = dot(v, vec3<f32>(0.2126, 0.7152, 0.0722));
            by = mix(tint, vec3<f32>(1.0), lum);
        }
        t = vec4<f32>(min(t.rgb * mix(vec3<f32>(1.0), by, op), vec3<f32>(1.0)), t.a);
        t = shown(t, flags);
        return vec4<f32>(t.rgb * t.a, t.a);
    }
    if (kind == 8.0) {
        let size = i.map_t.zw;
        let c = vec2<f32>(
            i.map.x * i.px.x + i.map.y * i.px.y + i.map_t.x,
            i.map.z * i.px.x + i.map.w * i.px.y + i.map_t.y,
        );
        if (c.x < 0.0 || c.y < 0.0 || c.x >= size.x || c.y >= size.y) {
            discard;
        }
        let flags = u32(i.params.y + 0.5);
        // (canvas pixels a screen pixel)
        let k = length(vec2<f32>(i.map.x, i.map.z));
        let paper = paper_at(c, size, u32(i.params.x + 0.5), k);
        var t: vec4<f32>;
        if ((flags & 8u) != 0u) {
            // squinting: blurred as kind 4's (its look already shown), on the paper
            t = squinted(canvas, c, size, 6.0 * k, flags);
            let under = t.rgb * t.a + vec3<f32>(1.0 - t.a);
            return vec4<f32>(under * paper, 1.0);
        }
        if ((flags & 1u) == 1u) {
            t = textureLoad(canvas, vec2<i32>(floor(c)), 0);
        } else {
            t = textureSampleLevel(canvas, samp, c / size, 0.0);
        }
        // (see-through: the paper; paint multiplied into it, as ink on that sheet)
        let under = t.rgb * t.a + vec3<f32>(1.0 - t.a);
        t = shown(vec4<f32>(under * paper, 1.0), flags);
        return vec4<f32>(t.rgb * t.a, t.a);
    }
    if (kind == 10.0) {
        let r = min(i.params.x, min(i.half_size.x, i.half_size.y));
        let cover = clamp(0.5 - round_box(i.local, i.half_size, r), 0.0, 1.0);
        let size = i.map_t.zw;
        var under = vec4<f32>(0.0);
        if (size.x > 0.0 && size.y > 0.0) {
            let c = vec2<f32>(
                i.map.x * i.px.x + i.map.y * i.px.y + i.map_t.x,
                i.map.z * i.px.x + i.map.w * i.px.y + i.map_t.y,
            );
            // (frame pixels to canvas pixels: the map's scale)
            let k = length(vec2<f32>(i.map.x, i.map.z));
            let reach = max(i.params.y, 1.0) * k;
            // the canvas's own edge is blurred as the drawing is: it fades out across it
            let side = smoothstep(vec2<f32>(-reach), vec2<f32>(reach), min(c, size - c));
            let shows = side.x * side.y;
            if (shows > 0.0) {
                let at = clamp(c, vec2<f32>(0.5), size - vec2<f32>(0.5));
                let t = squinted(canvas, at, size, reach, 0u);
                under = vec4<f32>(t.rgb * t.a, t.a) * shows;
            }
        }
        // (params.z: how much of the panel shows, its fade; the tint is faded already. On
        // a P3 screen showing a P3 canvas, the tint into P3 numbers as the canvas's are)
        var tint = i.fill;
        if (pc.out_p3 == 1u && pc.canvas_p3 == 1u) {
            tint = srgb_to_p3(tint);
        }
        // (#1167: what shows through is mostly the panel's own colour, the drawing a hint
        // in it: over white paper a dark menu stays dark and readable)
        let own = tint.rgb / max(tint.a, 0.0001);
        // (where there's no drawing under it, round the canvas, it's its own colour: what
        // else is there, a slider or a label, never shows through its words)
        let seen = vec4<f32>(own * (1.0 - FROST_SHOW * under.a) + under.rgb * FROST_SHOW, 1.0);
        return (tint + seen * max(i.params.z - i.fill.a, 0.0)) * cover;
    }
    if (kind == 9.0) {
        let r = min(i.params.x, min(i.half_size.x, i.half_size.y));
        let d = round_box(i.local, i.half_size, r);
        let cover = clamp(0.5 - d, 0.0, 1.0);
        let a = i.fill.rgb / max(i.fill.a, 0.0001);
        let b = i.border_color.rgb / max(i.border_color.a, 0.0001);
        let p = i.local + i.half_size;
        let c = clamp(pattern_at(p, u32(i.map.x + 0.5), a, b), vec3<f32>(0.0), vec3<f32>(1.0));
        return vec4<f32>(c, 1.0) * cover;
    }
    if (kind == 1.0) {
        return i.fill * textureSampleLevel(atlas, samp, i.uv, 0.0).a;
    }
    if (kind == 2.0) {
        return textureSampleLevel(atlas, samp, i.uv, 0.0) * i.fill.a;
    }
    let r = min(i.params.x, min(i.half_size.x, i.half_size.y));
    let d = round_box(i.local, i.half_size, r);
    if (kind == 3.0) {
        // where along the direction this pixel is, 0 to 1 across the rectangle
        let dir = i.uv_dir;
        let span = abs(dir.x) * i.half_size.x + abs(dir.y) * i.half_size.y;
        let t = clamp((dot(i.local, dir) / max(span, 0.0001)) * 0.5 + 0.5, 0.0, 1.0);
        return mix(i.fill, i.border_color, t) * clamp(0.5 - d, 0.0, 1.0);
    }
    let blur = i.params.z;
    if (blur > 0.0) {
        // a soft shadow: fades over `blur` pixels either side of the edge
        let a = 1.0 - smoothstep(-blur, blur, d);
        return i.fill * a;
    }
    let cover = clamp(0.5 - d, 0.0, 1.0);
    let bw = i.params.y;
    if (bw > 0.0) {
        let inner = clamp(0.5 - (d + bw), 0.0, 1.0);
        return mix(i.border_color, i.fill, inner) * cover;
    }
    return i.fill * cover;
}
