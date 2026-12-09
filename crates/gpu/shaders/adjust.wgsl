// Adjust previews on the GPU: a layer's pixels (premultiplied linear fix15, as the brush
// engine keeps them) blurred and colour-changed with the CPU path's own arithmetic
// (`brush::adjust::adjust_tiles`): three box blurs across then down, then hue / saturation,
// brightness, contrast, colour balance, curves / levels and a gradient map on the
// unpremultiplied sRGB colour.
//
// Passes: `load` (the packed pixels → floats), `blur_h` / `blur_v` (one box blur's half),
// `finish` (rounded as the CPU rounds, coloured, packed again).

struct Params {
    w: u32,
    h: u32,
    // box blur radius (0: none)
    r: u32,
    // 1 blurred, 2 colour changed, 4 recolour, 8 balance, 16 balance keeps lightness,
    // 32 tone (curves / levels), 64 gradient map
    flags: u32,
    hue: f32,
    saturation: f32,
    brightness: f32,
    contrast: f32,
    recolour: vec4<f32>,
}

@group(0) @binding(0) var<storage, read> params: Params;
// linear fix15 (0..=32768) → sRGB 0–1 (the brush engine's own table)
@group(0) @binding(1) var<storage, read> srgb: array<f32>;
// tone 3×256, balance 3×256, gradient map 256×3 (each 0–255)
@group(0) @binding(2) var<storage, read> tables: array<u32>;
// two words a pixel: r | g << 16, b | a << 16
@group(0) @binding(3) var<storage, read> src: array<u32>;
@group(0) @binding(4) var<storage, read_write> a_buf: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read_write> b_buf: array<vec4<f32>>;
@group(0) @binding(6) var<storage, read_write> dst: array<u32>;

// pixels each blur invocation slides over
const RUN: u32 = 16u;

fn unpack(i: u32) -> vec4<u32> {
    let lo = src[2u * i];
    let hi = src[2u * i + 1u];
    return vec4<u32>(lo & 0xffffu, lo >> 16u, hi & 0xffffu, hi >> 16u);
}

@compute @workgroup_size(64, 1, 1)
fn load(@builtin(global_invocation_id) id: vec3<u32>) {
    let n = params.w * params.h;
    let i = id.x + id.y * 65535u * 64u;
    if i >= n {
        return;
    }
    a_buf[i] = vec4<f32>(unpack(i));
}

// along a row: pixels [s, s + RUN) of row y, from a_buf into b_buf
@compute @workgroup_size(64, 1, 1)
fn blur_h(@builtin(global_invocation_id) id: vec3<u32>) {
    let w = params.w;
    let s = id.x * RUN;
    let y = id.y;
    if s >= w || y >= params.h {
        return;
    }
    let r = i32(params.r);
    let k = 1.0 / f32(2 * r + 1);
    let row = y * w;
    var sum = vec4<f32>(0.0);
    for (var j = i32(s) - r; j <= i32(s) + r; j++) {
        if j >= 0 && j < i32(w) {
            sum += a_buf[row + u32(j)];
        }
    }
    let end = min(s + RUN, w);
    for (var x = s; x < end; x++) {
        b_buf[row + x] = sum * k;
        let add = i32(x) + r + 1;
        if add < i32(w) {
            sum += a_buf[row + u32(add)];
        }
        let sub = i32(x) - r;
        if sub >= 0 {
            sum -= a_buf[row + u32(sub)];
        }
    }
}

// down a column: pixels [s, s + RUN) of column x, from b_buf into a_buf
@compute @workgroup_size(64, 1, 1)
fn blur_v(@builtin(global_invocation_id) id: vec3<u32>) {
    let w = params.w;
    let h = params.h;
    let x = id.x;
    let s = id.y * RUN;
    if x >= w || s >= h {
        return;
    }
    let r = i32(params.r);
    let k = 1.0 / f32(2 * r + 1);
    var sum = vec4<f32>(0.0);
    for (var j = i32(s) - r; j <= i32(s) + r; j++) {
        if j >= 0 && j < i32(h) {
            sum += b_buf[u32(j) * w + x];
        }
    }
    let end = min(s + RUN, h);
    for (var y = s; y < end; y++) {
        a_buf[y * w + x] = sum * k;
        let add = i32(y) + r + 1;
        if add < i32(h) {
            sum += b_buf[u32(add) * w + x];
        }
        let sub = i32(y) - r;
        if sub >= 0 {
            sum -= b_buf[u32(sub) * w + x];
        }
    }
}

// Rust's round (half away from zero), for the values here (never below −0.5)
fn rnd(v: f32) -> f32 {
    return floor(v + 0.5);
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        return c / 12.92;
    }
    return pow((c + 0.055) / 1.055, 2.4);
}

fn rem6(v: f32) -> f32 {
    let r = v - 6.0 * trunc(v / 6.0);
    return select(r, r + 6.0, r < 0.0);
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> vec3<f32> {
    var out = vec3<f32>(0.0);
    let ns = vec3<f32>(5.0, 3.0, 1.0);
    for (var i = 0; i < 3; i++) {
        let k = rem6(ns[i] + h * 6.0);
        out[i] = v - v * s * clamp(min(k, 4.0 - k), 0.0, 1.0);
    }
    return out;
}

fn rgb_to_hsv(c: vec3<f32>) -> vec3<f32> {
    let mx = max(max(c.x, c.y), c.z);
    let d = mx - min(min(c.x, c.y), c.z);
    var h = 0.0;
    if d == 0.0 {
        h = 0.0;
    } else if mx == c.x {
        h = rem6((c.y - c.z) / d) / 6.0;
    } else if mx == c.y {
        h = ((c.z - c.x) / d + 2.0) / 6.0;
    } else {
        h = ((c.x - c.y) / d + 4.0) / 6.0;
    }
    var s = 0.0;
    if mx != 0.0 {
        s = d / mx;
    }
    return vec3<f32>(h, s, mx);
}

// a 0–255 table (starting at word `base`) read at v (0–1), between entries
fn lut_at(base: u32, v: f32) -> f32 {
    let f = clamp(v, 0.0, 1.0) * 255.0;
    let i = u32(floor(f));
    let k = fract(f);
    let j = min(i + 1u, 255u);
    return (f32(tables[base + i]) * (1.0 - k) + f32(tables[base + j]) * k) / 255.0;
}

fn luma601(c: vec3<f32>) -> f32 {
    return 0.299 * c.x + 0.587 * c.y + 0.114 * c.z;
}

// the brush engine's keep_luma: the same change to all three, and where that leaves the
// 0–1 range, less colour (towards the grey of that lightness)
fn keep_luma(c: vec3<f32>, y0: f32) -> vec3<f32> {
    let y = clamp(y0, 0.0, 1.0);
    let d = y - luma601(c);
    let moved = c + vec3<f32>(d);
    var k = 1.0;
    for (var i = 0; i < 3; i++) {
        let v = moved[i];
        if v > 1.0 {
            k = min(k, (1.0 - y) / (v - y));
        } else if v < 0.0 {
            k = min(k, y / (y - v));
        }
    }
    return clamp(vec3<f32>(y) + (moved - vec3<f32>(y)) * k, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn colour_op(c0: vec3<f32>) -> vec3<f32> {
    let f = params.flags;
    var c = c0;
    if (f & 4u) != 0u {
        c = params.recolour.xyz;
    }
    if params.hue != 0.0 || params.saturation != 0.0 {
        let hsv = rgb_to_hsv(c);
        c = hsv_to_rgb(
            hsv.x + params.hue / 360.0,
            clamp(hsv.y * (1.0 + params.saturation), 0.0, 1.0),
            hsv.z
        );
    }
    if params.brightness != 0.0 {
        c = c + vec3<f32>(params.brightness * 0.5);
    }
    if params.contrast != 0.0 {
        var k = 1.0 + params.contrast;
        if params.contrast >= 0.0 {
            k = 1.0 / (1.0 - min(params.contrast, 0.95));
        }
        c = (c - vec3<f32>(0.5)) * k + vec3<f32>(0.5);
    }
    c = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    if (f & 8u) != 0u {
        let before = c;
        c = vec3<f32>(lut_at(768u, c.x), lut_at(1024u, c.y), lut_at(1280u, c.z));
        if (f & 16u) != 0u {
            c = keep_luma(c, luma601(before));
        }
    }
    if (f & 32u) != 0u {
        c = vec3<f32>(lut_at(0u, c.x), lut_at(256u, c.y), lut_at(512u, c.z));
    }
    if (f & 64u) != 0u {
        let l = 0.2126 * c.x + 0.7152 * c.y + 0.0722 * c.z;
        let g = clamp(l, 0.0, 1.0) * 255.0;
        let i = u32(floor(g));
        let t = fract(g);
        let j = min(i + 1u, 255u);
        for (var k = 0u; k < 3u; k++) {
            c[k] = (f32(tables[1536u + i * 3u + k]) * (1.0 - t)
                + f32(tables[1536u + j * 3u + k]) * t) / 255.0;
        }
    }
    return c;
}

@compute @workgroup_size(64, 1, 1)
fn finish(@builtin(global_invocation_id) id: vec3<u32>) {
    let n = params.w * params.h;
    let i = id.x + id.y * 65535u * 64u;
    if i >= n {
        return;
    }
    var p: vec4<u32>;
    if (params.flags & 1u) != 0u {
        // as the CPU's blur rounds: alpha first, colour never past it
        let v = a_buf[i];
        let a = u32(clamp(rnd(v.w), 0.0, 32768.0));
        if a > 0u {
            p = vec4<u32>(
                min(u32(max(rnd(v.x), 0.0)), a),
                min(u32(max(rnd(v.y), 0.0)), a),
                min(u32(max(rnd(v.z), 0.0)), a),
                a
            );
        } else {
            p = vec4<u32>(0u);
        }
    } else {
        p = unpack(i);
    }
    if (params.flags & 2u) != 0u && p.w != 0u {
        // unpremultiplied (exactly: c × ONE / a, floored), changed, premultiplied again
        let a = p.w;
        let c = vec3<f32>(
            srgb[min((p.x * 32768u) / a, 32768u)],
            srgb[min((p.y * 32768u) / a, 32768u)],
            srgb[min((p.z * 32768u) / a, 32768u)]
        );
        let al = f32(a) / 32768.0;
        let o = colour_op(c);
        for (var k = 0u; k < 3u; k++) {
            p[k] = u32(rnd(srgb_to_linear(clamp(o[k], 0.0, 1.0)) * al * 32768.0));
        }
        p.w = u32(rnd(al * 32768.0));
    }
    dst[2u * i] = p.x | (p.y << 16u);
    dst[2u * i + 1u] = p.z | (p.w << 16u);
}
