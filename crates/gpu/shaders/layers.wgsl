// The layers composited on the GPU (`Compositor`, src/layers.rs): each pixel of the tiles
// that changed, from every layer's tile there, over white paper, as the brush engine's
// `composite_pixel_on` does it (crates/brush/src/layers.rs), then the onion skin multiplied
// underneath as the app's `onion::compose` does. The arithmetic is the CPU's, step by step,
// so the two agree to within one level a channel.
//
// Tiles are 64 x 64 premultiplied linear fix15 RGBA (0..=32768), two words a pixel.

struct Frame {
    words: array<u32>,
}

@group(0) @binding(0) var<storage, read> atlas: array<u32>;
@group(0) @binding(1) var<storage, read> frame: Frame;
// linear fix15 (0..=32768) -> sRGB 0-1: the brush engine's own table
@group(0) @binding(2) var<storage, read> lut: array<f32>;
// the picture, BGRA8 a word
@group(0) @binding(3) var<storage, read_write> out: array<u32>;
// the bottom layers kept composited (the prefix): each pixel's colour and the alpha clipped
// layers show through after them, four words a pixel
@group(0) @binding(4) var<storage, read_write> prefix: array<u32>;

const EMPTY: u32 = 0xffffffffu;
const ONE: u32 = 32768u;
// the frame's header (see `Compositor::write_frame`)
const H_W: u32 = 0u;
const H_H: u32 = 1u;
const H_TX: u32 = 2u;
const H_NT: u32 = 3u;
const H_NL: u32 = 4u;
const H_NO: u32 = 5u;
const H_PK: u32 = 7u;
// 1: the pixels are Display P3, shown converted to sRGB (the screen's)
const H_DISPLAY: u32 = 8u;
// the most layers each tile's tables have a row for (128, or 32 on a very big canvas)
const H_ML: u32 = 9u;
const REBUILD: u32 = 0x80000000u;
const LAYERS: u32 = 16u;
// (room for 128 layers' descriptions, then 4 onion entries')
const ONIONS: u32 = 528u;
// each onion entry's shift (shift & trace): x, y, the turn's cosine and sine
const ONION_SHIFTS: u32 = 544u;
const DIRTY: u32 = 560u;

fn w(i: u32) -> u32 {
    return frame.words[i];
}

fn px(slot: u32, i: u32) -> vec4<u32> {
    let b = slot * 8192u + i * 2u;
    let lo = atlas[b];
    let hi = atlas[b + 1u];
    return vec4<u32>(lo & 0xffffu, lo >> 16u, hi & 0xffffu, hi >> 16u);
}

// lut[min(c * 32768 / a, 32768)], the integer division done in floats and made exact
fn ch(c: u32, a: u32) -> f32 {
    if a == ONE {
        return lut[min(c, ONE)];
    }
    let n = c * ONE;
    var q = min(u32(f32(n) / f32(a)), ONE + 1u);
    if q * a > n {
        q -= 1u;
    } else if (q + 1u) * a <= n {
        q += 1u;
    }
    return lut[min(q, ONE)];
}

// (unpremultiplied sRGB colour, alpha 0-1)
fn unpremul(p: vec4<u32>) -> vec4<f32> {
    if p.w == 0u {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(ch(p.x, p.w), ch(p.y, p.w), ch(p.z, p.w), f32(p.w) / f32(ONE));
}

// ---- groups with a blend of their own: put together onto transparency, as the brush
// engine's `composite_pixel_alpha` (premultiplied fix15, `merge_pixel` for each layer) ----

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        return c / 12.92;
    }
    return pow((c + 0.055) / 1.055, 2.4);
}

// straight sRGB colour and alpha to premultiplied fix15, as `premul_fix15`
fn premul_fix15(c: vec3<f32>, alpha: f32) -> vec4<u32> {
    let a = clamp(alpha, 0.0, 1.0);
    if a <= 0.0 {
        return vec4<u32>(0u);
    }
    let f = vec3<f32>(
        srgb_to_linear(clamp(c.x, 0.0, 1.0)),
        srgb_to_linear(clamp(c.y, 0.0, 1.0)),
        srgb_to_linear(clamp(c.z, 0.0, 1.0)),
    ) * a * f32(ONE);
    return vec4<u32>(vec3<u32>(floor(f + 0.5)), u32(floor(a * f32(ONE) + 0.5)));
}

// `src` over `dst` (possibly transparent) at `opacity` in blend mode `mode`, as `merge_pixel`
fn merge_mode(dst: vec4<u32>, src: vec4<u32>, opacity: f32, mode: u32) -> vec4<u32> {
    let s = unpremul(src);
    let a_s = s.w * opacity;
    if a_s <= 0.0 {
        return dst;
    }
    let b = unpremul(dst);
    let a_o = a_s + b.w * (1.0 - a_s);
    let mixed = mix3(mode, b.xyz, s.xyz);
    let p = a_s * (1.0 - b.w) * s.xyz + a_s * b.w * mixed + (1.0 - a_s) * b.w * b.xyz;
    return premul_fix15(p / a_o, a_o);
}

fn mask_value(p: vec4<u32>) -> f32 {
    let u = unpremul(p);
    let lum = 0.2126 * u.x + 0.7152 * u.y + 0.0722 * u.z;
    return clamp(1.0 - u.w + u.w * lum, 0.0, 1.0);
}

// The blend modes, in the brush engine's `Blend::ALL` order (its `mix` / `mix3`, W3C
// Compositing and Blending): 0 normal, 1 multiply, 2 screen, 3 overlay, 4 darken,
// 5 lighten, 6 add, 7 colour burn, 8 linear burn, 9 darker colour, 10 colour dodge,
// 11 lighter colour, 12 soft light, 13 hard light, 14 vivid light, 15 linear light,
// 16 pin light, 17 hard mix, 18 difference, 19 exclusion, 20 subtract, 21 divide, 22 hue,
// 23 saturation, 24 colour, 25 luminosity.

fn hard_light(cb: f32, cs: f32) -> f32 {
    if cs <= 0.5 {
        return 2.0 * cb * cs;
    }
    return 1.0 - 2.0 * (1.0 - cb) * (1.0 - cs);
}

fn color_burn(cb: f32, cs: f32) -> f32 {
    if cb >= 1.0 {
        return 1.0;
    }
    if cs <= 0.0 {
        return 0.0;
    }
    return 1.0 - min((1.0 - cb) / cs, 1.0);
}

fn color_dodge(cb: f32, cs: f32) -> f32 {
    if cb <= 0.0 {
        return 0.0;
    }
    if cs >= 1.0 {
        return 1.0;
    }
    return min(cb / (1.0 - cs), 1.0);
}

fn mix_one(m: u32, cb: f32, cs: f32) -> f32 {
    switch m {
        case 1u: {
            return cb * cs;
        }
        case 2u: {
            return cb + cs - cb * cs;
        }
        case 3u: {
            return hard_light(cs, cb);
        }
        case 4u: {
            return min(cb, cs);
        }
        case 5u: {
            return max(cb, cs);
        }
        case 6u: {
            return min(cb + cs, 1.0);
        }
        case 7u: {
            return color_burn(cb, cs);
        }
        case 8u: {
            return max(cb + cs - 1.0, 0.0);
        }
        case 10u: {
            return color_dodge(cb, cs);
        }
        case 12u: {
            if cs <= 0.5 {
                return cb - (1.0 - 2.0 * cs) * cb * (1.0 - cb);
            }
            var d = sqrt(cb);
            if cb <= 0.25 {
                d = ((16.0 * cb - 12.0) * cb + 4.0) * cb;
            }
            return cb + (2.0 * cs - 1.0) * (d - cb);
        }
        case 13u: {
            return hard_light(cb, cs);
        }
        case 14u: {
            if cs <= 0.5 {
                return color_burn(cb, 2.0 * cs);
            }
            return color_dodge(cb, 2.0 * cs - 1.0);
        }
        case 15u: {
            return clamp(cb + 2.0 * cs - 1.0, 0.0, 1.0);
        }
        case 16u: {
            if cs <= 0.5 {
                return min(cb, 2.0 * cs);
            }
            return max(cb, 2.0 * cs - 1.0);
        }
        case 17u: {
            return select(0.0, 1.0, cb + cs >= 1.0);
        }
        case 18u: {
            return abs(cb - cs);
        }
        case 19u: {
            return cb + cs - 2.0 * cb * cs;
        }
        case 20u: {
            return max(cb - cs, 0.0);
        }
        case 21u: {
            if cb <= 0.0 {
                return 0.0;
            }
            if cs <= 0.0 {
                return 1.0;
            }
            return min(cb / cs, 1.0);
        }
        default: {
            return cs;
        }
    }
}

fn lum3(c: vec3<f32>) -> f32 {
    return 0.3 * c.x + 0.59 * c.y + 0.11 * c.z;
}

fn clip_color(c0: vec3<f32>) -> vec3<f32> {
    var c = c0;
    let l = lum3(c);
    let n = min(c.x, min(c.y, c.z));
    let x = max(c.x, max(c.y, c.z));
    if n < 0.0 {
        let d = l - n;
        if d > 0.0 {
            c = l + (c - l) * l / d;
        } else {
            c = vec3<f32>(l);
        }
    }
    if x > 1.0 {
        let d = x - l;
        if d > 0.0 {
            c = l + (c - l) * (1.0 - l) / d;
        } else {
            c = vec3<f32>(l);
        }
    }
    return c;
}

fn set_lum(c: vec3<f32>, l: f32) -> vec3<f32> {
    return clip_color(c + (l - lum3(c)));
}

fn sat3(c: vec3<f32>) -> f32 {
    return max(c.x, max(c.y, c.z)) - min(c.x, min(c.y, c.z));
}

fn set_sat(c: vec3<f32>, s: f32) -> vec3<f32> {
    let x = max(c.x, max(c.y, c.z));
    let n = min(c.x, min(c.y, c.z));
    if x > n {
        return (c - n) * s / (x - n);
    }
    return vec3<f32>(0.0);
}

fn mix3(m: u32, cb: vec3<f32>, cs: vec3<f32>) -> vec3<f32> {
    switch m {
        case 9u: {
            return select(cb, cs, lum3(cs) < lum3(cb));
        }
        case 11u: {
            return select(cb, cs, lum3(cs) > lum3(cb));
        }
        case 22u: {
            return set_lum(set_sat(cs, sat3(cb)), lum3(cb));
        }
        case 23u: {
            return set_lum(set_sat(cb, sat3(cs)), lum3(cb));
        }
        case 24u: {
            return set_lum(cs, lum3(cb));
        }
        case 25u: {
            return set_lum(cb, lum3(cs));
        }
        default: {
            return vec3<f32>(mix_one(m, cb.x, cs.x), mix_one(m, cb.y, cs.y), mix_one(m, cb.z, cs.z));
        }
    }
}

// Rust's f32 `rem_euclid` (a remainder never negative)
fn rem_euclid(x: f32, m: f32) -> f32 {
    let r = x - m * trunc(x / m);
    if r < 0.0 {
        return r + m;
    }
    return r;
}

// byte i of the adjustment's words from word `at` on
fn byte_at(at: u32, i: u32) -> f32 {
    return f32((w(at + i / 4u) >> ((i % 4u) * 8u)) & 255u);
}

// a 0-255 table read at v (0-1), between entries (the brush engine's `lut_at`)
fn lut_at(at: u32, stride: u32, k: u32, v: f32) -> f32 {
    let f = clamp(v, 0.0, 1.0) * 255.0;
    let i = u32(floor(f));
    let t = f - trunc(f);
    let j = min(i + 1u, 255u);
    return (byte_at(at, i * stride + k) * (1.0 - t) + byte_at(at, j * stride + k) * t) / 255.0;
}

// an adjustment layer's change of one colour (sRGB 0-1), as the brush engine's
// `adjust::colour_op` makes it; the adjustment's words start at `at`
fn colour_op(at: u32, c0: vec3<f32>) -> vec3<f32> {
    var c = c0;
    let hue = bitcast<f32>(w(at));
    let sat = bitcast<f32>(w(at + 1u));
    let bright = bitcast<f32>(w(at + 2u));
    let contrast = bitcast<f32>(w(at + 3u));
    let flags = w(at + 4u);
    if (flags & 1u) != 0u {
        c = vec3<f32>(bitcast<f32>(w(at + 5u)), bitcast<f32>(w(at + 6u)), bitcast<f32>(w(at + 7u)));
    }
    if hue != 0.0 || sat != 0.0 {
        // rgb -> hsv
        let mx = max(max(c.x, c.y), c.z);
        let d = mx - min(min(c.x, c.y), c.z);
        var h = 0.0;
        if d == 0.0 {
            h = 0.0;
        } else if mx == c.x {
            h = rem_euclid((c.y - c.z) / d, 6.0) / 6.0;
        } else if mx == c.y {
            h = ((c.z - c.x) / d + 2.0) / 6.0;
        } else {
            h = ((c.x - c.y) / d + 4.0) / 6.0;
        }
        var s = 0.0;
        if mx != 0.0 {
            s = d / mx;
        }
        let v = mx;
        // the change, then back
        h = h + hue / 360.0;
        s = clamp(s * (1.0 + sat), 0.0, 1.0);
        var o = vec3<f32>(0.0);
        let ns = vec3<f32>(5.0, 3.0, 1.0);
        for (var k = 0u; k < 3u; k++) {
            let q = rem_euclid(ns[k] + h * 6.0, 6.0);
            o[k] = v - v * s * clamp(min(q, 4.0 - q), 0.0, 1.0);
        }
        c = o;
    }
    if bright != 0.0 {
        c = c + vec3<f32>(bright * 0.5);
    }
    if contrast != 0.0 {
        var f = 1.0 + contrast;
        if contrast >= 0.0 {
            f = 1.0 / (1.0 - min(contrast, 0.95));
        }
        c = (c - vec3<f32>(0.5)) * f + vec3<f32>(0.5);
    }
    c = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    if (flags & 8u) != 0u {
        // colour balance: R, G, B tables; the lightness kept when asked (less colour where
        // keeping it would leave 0-1), as the brush engine's `keep_luma`
        let before = c;
        c = vec3<f32>(lut_at(at + 392u, 1u, 0u, c.x), lut_at(at + 392u + 64u, 1u, 0u, c.y), lut_at(at + 392u + 128u, 1u, 0u, c.z));
        if (flags & 16u) != 0u {
            let luma = vec3<f32>(0.299, 0.587, 0.114);
            let y = clamp(dot(before, luma), 0.0, 1.0);
            let moved = c + vec3<f32>(y - dot(c, luma));
            var k = 1.0;
            for (var i = 0u; i < 3u; i++) {
                if moved[i] > 1.0 {
                    k = min(k, (1.0 - y) / (moved[i] - y));
                } else if moved[i] < 0.0 {
                    k = min(k, y / (y - moved[i]));
                }
            }
            c = clamp(vec3<f32>(y) + (moved - vec3<f32>(y)) * k, vec3<f32>(0.0), vec3<f32>(1.0));
        }
    }
    if (flags & 2u) != 0u {
        // curves / levels: R, G, B tables one after the other
        c = vec3<f32>(lut_at(at + 8u, 1u, 0u, c.x), lut_at(at + 8u + 64u, 1u, 0u, c.y), lut_at(at + 8u + 128u, 1u, 0u, c.z));
    }
    if (flags & 4u) != 0u {
        // the gradient map: 256 colours, three bytes each
        let l = clamp(0.2126 * c.x + 0.7152 * c.y + 0.0722 * c.z, 0.0, 1.0);
        c = vec3<f32>(lut_at(at + 200u, 3u, 0u, l), lut_at(at + 200u, 3u, 1u, l), lut_at(at + 200u, 3u, 2u, l));
    }
    return c;
}

// sRGB's tone curve, both ways
fn decode_srgb(v: f32) -> f32 {
    if v <= 0.04045 {
        return v / 12.92;
    }
    return pow((v + 0.055) / 1.055, 2.4);
}
fn encode_srgb(v: f32) -> f32 {
    if v <= 0.0031308 {
        return v * 12.92;
    }
    return 1.055 * pow(v, 1.0 / 2.4) - 0.055;
}

// a Display P3 pixel (bytes) as sRGB's, clipped to its gamut (crates/colour's matrix)
fn p3_to_srgb8(p: vec3<u32>) -> vec3<u32> {
    let l = vec3<f32>(
        decode_srgb(f32(p.x) / 255.0),
        decode_srgb(f32(p.y) / 255.0),
        decode_srgb(f32(p.z) / 255.0),
    );
    let r = 1.2249401762805598 * l.x - 0.22494017628055996 * l.y;
    let g = -0.04205695470968816 * l.x + 1.0420569547096882 * l.y;
    let b = -0.019637554590334432 * l.x - 0.07863604555063189 * l.y + 1.0982736001409663 * l.z;
    return vec3<u32>(
        to8(encode_srgb(clamp(r, 0.0, 1.0))),
        to8(encode_srgb(clamp(g, 0.0, 1.0))),
        to8(encode_srgb(clamp(b, 0.0, 1.0))),
    );
}

// round(v * 255) for v in 0..=1, as Rust's `round` (half away from zero)
fn to8(v: f32) -> u32 {
    return u32(floor(v * 255.0 + 0.5));
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) g: vec3<u32>) {
    let entry = w(DIRTY + g.z);
    let t = entry & ~REBUILD;
    let rebuild = (entry & REBUILD) != 0u;
    let tx = w(H_TX);
    let nt = w(H_NT);
    let x = (t % tx) * 64u + g.x;
    let y = (t / tx) * 64u + g.y;
    let width = w(H_W);
    if x >= width || y >= w(H_H) {
        return;
    }
    let i = g.y * 64u + g.x;
    let nl = w(H_NL);
    let no = w(H_NO);
    let colour_table = DIRTY + nt;
    let ml = w(H_ML);
    let mask_table = colour_table + ml * nt;
    let onion_table = mask_table + ml * nt;
    let adjust_table = onion_table + 4u * nt;

    var dst = vec3<f32>(1.0, 1.0, 1.0);
    // the alpha of the nearest unclipped layer: what clipped layers above it show through
    var base = 0.0;
    // the prefix: gone on from (kept), or made again on the way
    let pk = w(H_PK);
    let q = (y * width + x) * 4u;
    var first = 0u;
    if pk > 0u && !rebuild {
        dst = vec3<f32>(bitcast<f32>(prefix[q]), bitcast<f32>(prefix[q + 1u]), bitcast<f32>(prefix[q + 2u]));
        base = bitcast<f32>(prefix[q + 3u]);
        first = pk;
    }
    // groups with a blend of their own: how deep in them, the one being put together, and
    // what's set aside while it is (the picture so far, or the group it's in)
    var depth = 0u;
    var acc = vec4<u32>(0u);
    var s_dst = vec3<f32>(0.0);
    var s_acc: array<vec4<u32>, 4>;
    var s_base: array<f32, 4>;
    for (var l = first; l < nl; l++) {
        if rebuild && l == pk {
            prefix[q] = bitcast<u32>(dst.x);
            prefix[q + 1u] = bitcast<u32>(dst.y);
            prefix[q + 2u] = bitcast<u32>(dst.z);
            prefix[q + 3u] = bitcast<u32>(base);
        }
        let opacity = bitcast<f32>(w(LAYERS + l * 4u));
        let blend = w(LAYERS + l * 4u + 1u);
        let flags = w(LAYERS + l * 4u + 2u);
        let visible = (flags & 1u) != 0u;
        let clip = (flags & 2u) != 0u;
        if (flags & 8u) != 0u {
            // a group starts: put together onto transparency from here
            s_base[depth] = base;
            if depth == 0u {
                s_dst = dst;
            } else {
                s_acc[depth] = acc;
            }
            depth += 1u;
            acc = vec4<u32>(0u);
            base = 0.0;
            continue;
        }
        if (flags & 16u) != 0u {
            // it ends: laid as one layer (not clipped, no mask) over what was set aside
            let grp = acc;
            depth -= 1u;
            base = s_base[depth];
            if depth == 0u {
                dst = s_dst;
                let u = unpremul(grp);
                let a = u.w * opacity;
                base = select(0.0, a, visible);
                if visible && a > 0.0 {
                    let b = mix3(blend, dst, u.xyz);
                    dst += (b - dst) * a;
                }
            } else {
                acc = s_acc[depth];
                base = select(0.0, unpremul(grp).w * opacity, visible);
                if visible && opacity > 0.0 && grp.w != 0u {
                    acc = merge_mode(acc, grp, opacity, blend);
                }
            }
            continue;
        }
        if depth > 0u {
            // inside one, as `composite_pixel_alpha`
            let ms = w(mask_table + l * nt + t);
            var m = 1.0;
            if ms != EMPTY {
                m = mask_value(px(ms, i));
            }
            if (flags & 4u) != 0u {
                var a = opacity * m;
                if clip {
                    a *= base;
                }
                if visible && a > 0.0 && acc.w > 0u {
                    let u = unpremul(acc);
                    let c = colour_op(adjust_table + w(LAYERS + l * 4u + 3u) * 584u, u.xyz);
                    acc = premul_fix15(u.xyz + (c - u.xyz) * a, u.w);
                }
                continue;
            }
            let slot = w(colour_table + l * nt + t);
            var p = vec4<u32>(0u);
            if slot != EMPTY {
                p = px(slot, i);
            }
            var a = opacity * m;
            if clip {
                a *= base;
            } else {
                base = select(0.0, unpremul(p).w * a, visible);
            }
            if !visible || a <= 0.0 || p.w == 0u {
                continue;
            }
            acc = merge_mode(acc, p, a, blend);
            continue;
        }
        if (flags & 4u) != 0u {
            // an adjustment layer: everything below changed, through its mask and opacity
            let ms = w(mask_table + l * nt + t);
            var m = 1.0;
            if ms != EMPTY {
                m = mask_value(px(ms, i));
            }
            var a = opacity * m;
            if clip {
                a *= base;
            }
            if visible && a > 0.0 {
                let c = colour_op(adjust_table + w(LAYERS + l * 4u + 3u) * 584u, dst);
                dst += (c - dst) * a;
            }
            continue;
        }
        let slot = w(colour_table + l * nt + t);
        if slot == EMPTY {
            if !clip {
                base = 0.0;
            }
            continue;
        }
        let u = unpremul(px(slot, i));
        let ms = w(mask_table + l * nt + t);
        var m = 1.0;
        if ms != EMPTY {
            m = mask_value(px(ms, i));
        }
        var a = u.w * opacity * m;
        if clip {
            a *= base;
        } else {
            base = select(0.0, a, visible);
        }
        if !visible || a <= 0.0 {
            continue;
        }
        let b = mix3(blend, dst, u.xyz);
        dst += (b - dst) * a;
    }
    if rebuild && pk == nl {
        prefix[q] = bitcast<u32>(dst.x);
        prefix[q + 1u] = bitcast<u32>(dst.y);
        prefix[q + 2u] = bitcast<u32>(dst.z);
        prefix[q + 3u] = bitcast<u32>(base);
    }
    var p = vec3<u32>(to8(clamp(dst.x, 0.0, 1.0)), to8(clamp(dst.y, 0.0, 1.0)), to8(clamp(dst.z, 0.0, 1.0)));

    // the onion skin: tinted lines laid over each other, farthest first
    if no > 0u {
        var rgb = vec3<f32>(0.0);
        var alpha = 0.0;
        for (var e = 0u; e < no; e++) {
            // where this pixel comes from in the entry's drawing: here, or (shifted) moved
            // back and turned back about the canvas's middle
            let sh = ONION_SHIFTS + e * 4u;
            let dx = bitcast<f32>(w(sh));
            let dy = bitcast<f32>(w(sh + 1u));
            let co = bitcast<f32>(w(sh + 2u));
            let si = bitcast<f32>(w(sh + 3u));
            var ts = t;
            var ii = i;
            if dx != 0.0 || dy != 0.0 || si != 0.0 || co != 1.0 {
                let cx = f32(width) * 0.5;
                let cy = f32(w(H_H)) * 0.5;
                let qx = f32(x) + 0.5 - cx - dx;
                let qy = f32(y) + 0.5 - cy - dy;
                let sx = co * qx + si * qy + cx;
                let sy = -si * qx + co * qy + cy;
                if sx < 0.0 || sy < 0.0 || sx >= f32(width) || sy >= f32(w(H_H)) {
                    continue;
                }
                let ix = u32(sx);
                let iy = u32(sy);
                ts = (iy / 64u) * tx + ix / 64u;
                ii = (iy % 64u) * 64u + ix % 64u;
            }
            let slot = w(onion_table + e * nt + ts);
            if slot == EMPTY {
                continue;
            }
            let q = px(slot, ii);
            let sa = to8(f32(q.w) / f32(ONE));
            if sa == 0u {
                continue;
            }
            var tint = vec3<f32>(
                bitcast<f32>(w(ONIONS + e * 4u)),
                bitcast<f32>(w(ONIONS + e * 4u + 1u)),
                bitcast<f32>(w(ONIONS + e * 4u + 2u)),
            );
            // (a negative tint: the drawing's own colours)
            if tint.x < 0.0 {
                tint = unpremul(q).xyz;
            }
            let op = bitcast<f32>(w(ONIONS + e * 4u + 3u));
            let a = f32(sa) / 255.0 * op;
            let keep = alpha * (1.0 - a);
            let o = a + keep;
            rgb = (tint * a + rgb * keep) / max(o, 1e-6);
            alpha = o;
        }
        if alpha > 0.0 {
            let k = to8(alpha);
            if k != 0u {
                let n = vec3<u32>(to8(rgb.x), to8(rgb.y), to8(rgb.z));
                // p x (1 - k + k * tint), in 0-255 integers
                let m = vec3<u32>(65025u) - k * (vec3<u32>(255u) - n);
                p = (p * m + vec3<u32>(32512u)) / 65025u;
            }
        }
    }
    if w(H_DISPLAY) == 1u {
        p = p3_to_srgb8(p);
    }
    out[y * width + x] = p.z | (p.y << 8u) | (p.x << 16u) | (255u << 24u);
}
