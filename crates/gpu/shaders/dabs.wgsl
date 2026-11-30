// Brush dabs painted on the GPU (`Compositor::paint`, src/dabs.rs): each dab of a stroke into
// the tiles of a source in the atlas, as the brush engine paints it on the CPU (hokusai's
// `draw_dab_default`: libmypaint's mask and blend modes, the spectral "paint" mixing), then
// scaled by the stroke's texture (a picture tip, a dual tip, a grain: `DabStyle::factor`).
// The arithmetic is the CPU's, step by step, in the same integers, so the two agree to within
// a level a channel (the GPU's float division and fused multiply-adds round a little
// differently).
//
// A workgroup paints a quarter of a tile (16 rows): each invocation owns four pixels and takes
// them through every dab touching the tile, in the stroke's order. Pixels don't depend on each
// other, so no invocation waits for another.
//
// Tiles are 64 x 64 premultiplied linear fix15 RGBA (0..=32768), two words a pixel.

@group(0) @binding(0) var<storage, read_write> atlas: array<u32>;
// the tiles to paint: [count, then per tile: slot, tx, ty, first, n]
@group(0) @binding(1) var<storage, read> jobs: array<u32>;
// each tile's dabs (indices into `dabs`), in order
@group(0) @binding(2) var<storage, read> list: array<u32>;
// the dabs, DAB_WORDS each (see `dab` below and src/dabs.rs)
@group(0) @binding(3) var<storage, read> dabs: array<u32>;
// the pictures: [count, then per picture: first byte, w, h] and their bytes, packed
@group(0) @binding(4) var<storage, read> tex: array<u32>;
// dual-tip stamps: x, y, radius (floats)
@group(0) @binding(5) var<storage, read> stamps: array<f32>;

const ONE: u32 = 32768u;
const ONE_F: f32 = 32768.0;
const NONE: u32 = 0xffffffffu;
const DAB_WORDS: u32 = 40u;

// the words of a dab (floats unless noted)
const D_X: u32 = 0u;
const D_Y: u32 = 1u;
const D_R: u32 = 2u;
const D_HARD: u32 = 3u;
const D_ASPECT: u32 = 4u;
const D_CS: u32 = 5u;
const D_SN: u32 = 6u;
const D_AA: u32 = 7u;
const D_INV_R2: u32 = 8u;
const D_K1: u32 = 9u;
const D_K2: u32 = 10u;
const D_SRC: u32 = 11u; // 3 words: straight colour, fix15 (u32)
const D_FLAGS: u32 = 14u; // u32
const D_OP_NORMAL: u32 = 15u; // the passes' opacities, fix15 (u32)
const D_COLOR_A: u32 = 16u;
const D_OP_LOCK: u32 = 17u;
const D_OP_NORMAL_PAINT: u32 = 18u;
const D_OP_LOCK_PAINT: u32 = 19u;
const D_OP_COLORIZE: u32 = 20u;
const D_OP_POSTERIZE: u32 = 21u;
const D_POSTERIZE_NUM: u32 = 22u;
const D_TIP: u32 = 23u; // u32: a picture, or NONE
const D_TIP_CS: u32 = 24u;
const D_TIP_SN: u32 = 25u;
const D_TIP_R: u32 = 26u;
const D_TIP_ASPECT: u32 = 27u;
const D_DUAL: u32 = 28u; // u32
const D_STAMP_FIRST: u32 = 29u; // u32
const D_STAMP_N: u32 = 30u; // u32
const D_GRAIN: u32 = 31u; // u32
const D_GRAIN_SCALE: u32 = 32u;
const D_GRAIN_STRENGTH: u32 = 33u;

// the passes (`D_FLAGS`), as `draw_dab_default` decides them
const F_NORMAL: u32 = 1u;
const F_ERASER: u32 = 2u;
const F_LOCK: u32 = 4u;
const F_NORMAL_PAINT: u32 = 8u;
const F_ERASER_PAINT: u32 = 16u;
const F_LOCK_PAINT: u32 = 32u;
const F_COLORIZE: u32 = 64u;
const F_POSTERIZE: u32 = 128u;
const F_STYLED: u32 = 256u;

fn wd(d: u32, k: u32) -> u32 {
    return dabs[d * DAB_WORDS + k];
}
fn fd(d: u32, k: u32) -> f32 {
    return bitcast<f32>(dabs[d * DAB_WORDS + k]);
}

// ---- the mask (hokusai's `collect_dab_mask`) ----

fn opa_at(rr: f32, hardness: f32, k1: f32, k2: f32) -> f32 {
    if rr > 1.0 {
        return 0.0;
    }
    if hardness >= 1.0 {
        return 1.0;
    }
    if hardness <= 0.0 {
        return 1.0 - rr;
    }
    if rr <= hardness {
        return 1.0 + rr * k1;
    }
    return k2 * (1.0 - rr);
}

fn rr_at(px: f32, py: f32, x: f32, y: f32, aspect: f32, cs: f32, sn: f32, inv_r2: f32) -> f32 {
    let yy = py + 0.5 - y;
    let xx = px + 0.5 - x;
    let yyr = (yy * cs - xx * sn) * aspect;
    let xxr = yy * sn + xx * cs;
    return (yyr * yyr + xxr * xxr) * inv_r2;
}

fn r_sample(x: f32, y: f32, aspect: f32, sn: f32, cs: f32) -> f32 {
    let yyr = (y * cs - x * sn) * aspect;
    let xxr = y * sn + x * cs;
    return yyr * yyr + xxr * xxr;
}

fn rr_at_aa(px: f32, py: f32, x: f32, y: f32, aspect: f32, cs: f32, sn: f32, inv_r2: f32,
            r_aa_start: f32) -> f32 {
    let pixel_right = x - px;
    let pixel_bottom = y - py;
    let pixel_center_x = pixel_right - 0.5;
    let pixel_center_y = pixel_bottom - 0.5;
    let pixel_left = pixel_right - 1.0;
    let pixel_top = pixel_bottom - 1.0;
    var nearest_x = 0.0;
    var nearest_y = 0.0;
    var rr_near = 0.0;
    if !(pixel_left < 0.0 && pixel_right > 0.0 && pixel_top < 0.0 && pixel_bottom > 0.0) {
        // closest_point_to_line(cs, sn, centre)
        let l2 = cs * cs + sn * sn;
        let dot = pixel_center_x * cs + pixel_center_y * sn;
        let t = dot / l2;
        nearest_x = clamp(cs * t, pixel_left, pixel_right);
        nearest_y = clamp(sn * t, pixel_top, pixel_bottom);
        rr_near = r_sample(nearest_x, nearest_y, aspect, sn, cs) * inv_r2;
    }
    if rr_near > 1.0 {
        return rr_near;
    }
    // sign_point_in_line(centre, cs, -sn)
    let center_sign = (pixel_center_x - cs) * sn - cs * (pixel_center_y + sn);
    // sqrt(1 / pi), as the CPU rounds it
    let rad_area_1 = bitcast<f32>(0x3f106ebau);
    var farthest_x: f32;
    var farthest_y: f32;
    if center_sign < 0.0 {
        farthest_x = nearest_x - sn * rad_area_1;
        farthest_y = nearest_y + cs * rad_area_1;
    } else {
        farthest_x = nearest_x + sn * rad_area_1;
        farthest_y = nearest_y - cs * rad_area_1;
    }
    let r_far = r_sample(farthest_x, farthest_y, aspect, sn, cs);
    let rr_far = r_far * inv_r2;
    if r_far < r_aa_start {
        return (rr_far + rr_near) * 0.5;
    }
    let visibility_near = 1.0 - rr_near;
    let delta = rr_far - rr_near;
    let delta2 = 1.0 + delta;
    let visibility_near_norm = visibility_near / delta2;
    return 1.0 - visibility_near_norm;
}

// ---- spectral mixing (hokusai's `spectral`) ----

const WGM_EPSILON: f32 = 0.001;

fn fastlog2(x: f32) -> f32 {
    let vx = bitcast<u32>(x);
    let mx = bitcast<f32>((vx & 0x007fffffu) | 0x3f000000u);
    let y = f32(vx) * 1.1920929e-7;
    return y - 124.22552 - 1.4980303 * mx - 1.72588 / (0.3520887 + mx);
}

fn fastpow2(p: f32) -> f32 {
    var offset = 0.0;
    if p < 0.0 {
        offset = 1.0;
    }
    var clipp = p;
    if p < -126.0 {
        clipp = -126.0;
    }
    let w = i32(clipp);
    let z = clipp - f32(w) + offset;
    let bits = u32(8388608.0 * (clipp + 121.274055 + 27.728022 / (4.8425257 - z) - 1.4901291 * z));
    return bitcast<f32>(bits);
}

fn fastpow(x: f32, p: f32) -> f32 {
    return fastpow2(p * fastlog2(x));
}

const SPECTRAL_R = array<f32, 10>(0.009281362787953, 0.009732627042016, 0.011254252737167,
    0.015105578649573, 0.024797924177217, 0.083622585502406, 0.977865045723212,
    1.000000000000000, 0.999961046144372, 0.999999992756822);
const SPECTRAL_G = array<f32, 10>(0.002854127435775, 0.003917589679914, 0.012132151699187,
    0.748259205918013, 1.000000000000000, 0.865695937531795, 0.037477469241101,
    0.022816789725717, 0.021747419446456, 0.021384940572308);
const SPECTRAL_B = array<f32, 10>(0.537052150373386, 0.546646402401469, 0.575501819073983,
    0.258778829633924, 0.041709923751716, 0.012662638828324, 0.007485593127390,
    0.006766900622462, 0.006699764779016, 0.006676219883241);
const T0 = array<f32, 10>(0.026595621243689, 0.049779426257903, 0.022449850859496,
    -0.218453689278271, -0.256894883201278, 0.445881722194840, 0.772365886289756,
    0.194498761382537, 0.014038157587820, 0.007687264480513);
const T1 = array<f32, 10>(-0.032601672674412, -0.061021043498478, -0.052490001018404,
    0.206659098273522, 0.572496335158169, 0.317837248815438, -0.021216624031211,
    -0.019387668756117, -0.001521339050858, -0.000835181622534);
const T2 = array<f32, 10>(0.339475473216284, 0.635401374177222, 0.771520797089589,
    0.113222640692379, -0.055251113343776, -0.048222578468680, -0.012966666339586,
    -0.001523814504223, -0.000094718948810, -0.000051604594741);

// spectral_to_rgb(mix of the two colours' spectra, fac_a of a)
fn spectral_mix(a: vec3<f32>, b: vec3<f32>, fac_a: f32) -> vec3<f32> {
    let offset = 1.0 - WGM_EPSILON;
    let ar = a.x * offset + WGM_EPSILON;
    let ag = a.y * offset + WGM_EPSILON;
    let ab = a.z * offset + WGM_EPSILON;
    let br = b.x * offset + WGM_EPSILON;
    let bg = b.y * offset + WGM_EPSILON;
    let bb = b.z * offset + WGM_EPSILON;
    let fac_b = 1.0 - fac_a;
    var t = vec3<f32>(0.0);
    for (var i = 0u; i < 10u; i++) {
        let sa = SPECTRAL_R[i] * ar + SPECTRAL_G[i] * ag + SPECTRAL_B[i] * ab;
        let sb = SPECTRAL_R[i] * br + SPECTRAL_G[i] * bg + SPECTRAL_B[i] * bb;
        let m = fastpow(sa, fac_a) * fastpow(sb, fac_b);
        t.x += T0[i] * m;
        t.y += T1[i] * m;
        t.z += T2[i] * m;
    }
    return clamp((t - vec3<f32>(WGM_EPSILON)) / offset, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn spectral_blend_factor(x: f32) -> f32 {
    let b = x * 8.0 - 3.0;
    return clamp(0.5 + b / (1.0 + abs(b) * 1.65), 0.0, 1.0);
}

// ---- the blend modes (hokusai's `blend_*`), one pixel ----

fn blend_normal(p: vec4<u32>, mask: u32, src: vec3<u32>, opacity: u32) -> vec4<u32> {
    let opa_a = (mask * opacity) >> 15u;
    let opa_b = ONE - opa_a;
    return vec4<u32>(
        (opa_a * src.x + opa_b * p.x) >> 15u,
        (opa_a * src.y + opa_b * p.y) >> 15u,
        (opa_a * src.z + opa_b * p.z) >> 15u,
        opa_a + ((opa_b * p.w) >> 15u));
}

fn blend_normal_and_eraser(p: vec4<u32>, mask: u32, src: vec3<u32>, color_a: u32,
                           opacity: u32) -> vec4<u32> {
    var opa_a = (mask * opacity) >> 15u;
    let opa_b = ONE - opa_a;
    opa_a = (opa_a * color_a) >> 15u;
    return vec4<u32>(
        (opa_a * src.x + opa_b * p.x) >> 15u,
        (opa_a * src.y + opa_b * p.y) >> 15u,
        (opa_a * src.z + opa_b * p.z) >> 15u,
        opa_a + ((opa_b * p.w) >> 15u));
}

fn blend_lock_alpha(p: vec4<u32>, mask: u32, src: vec3<u32>, opacity: u32) -> vec4<u32> {
    var opa_a = (mask * opacity) >> 15u;
    let opa_b = ONE - opa_a;
    opa_a = (opa_a * p.w) >> 15u;
    return vec4<u32>(
        (opa_a * src.x + opa_b * p.x) >> 15u,
        (opa_a * src.y + opa_b * p.y) >> 15u,
        (opa_a * src.z + opa_b * p.z) >> 15u,
        p.w);
}

fn src_f(src: vec3<u32>) -> vec3<f32> {
    return vec3<f32>(f32(src.x) / ONE_F, f32(src.y) / ONE_F, f32(src.z) / ONE_F);
}

fn rgb_f(p: vec4<u32>) -> vec3<f32> {
    let a = f32(p.w);
    return vec3<f32>(f32(p.x) / a, f32(p.y) / a, f32(p.z) / a);
}

fn blend_normal_paint(p: vec4<u32>, mask: u32, src: vec3<u32>, opacity: u32) -> vec4<u32> {
    let opa_a = (mask * opacity) >> 15u;
    let opa_b = ONE - opa_a;
    let a_out = opa_a + ((opa_b * p.w) >> 15u);
    if p.w == 0u {
        return vec4<u32>(
            (opa_a * src.x + opa_b * p.x) >> 15u,
            (opa_a * src.y + opa_b * p.y) >> 15u,
            (opa_a * src.z + opa_b * p.z) >> 15u,
            a_out);
    }
    let fac_a = f32(opa_a) / f32(a_out);
    let s = spectral_mix(src_f(src), rgb_f(p), fac_a);
    let af = f32(a_out);
    return vec4<u32>(u32(s.x * af + 0.5), u32(s.y * af + 0.5), u32(s.z * af + 0.5), a_out);
}

fn blend_lock_alpha_paint(p: vec4<u32>, mask: u32, src: vec3<u32>, opacity: u32) -> vec4<u32> {
    var opa_a = (mask * opacity) >> 15u;
    let opa_b = ONE - opa_a;
    opa_a = (opa_a * p.w) >> 15u;
    if p.w == 0u {
        return vec4<u32>(
            (opa_a * src.x + opa_b * p.x) >> 15u,
            (opa_a * src.y + opa_b * p.y) >> 15u,
            (opa_a * src.z + opa_b * p.z) >> 15u,
            p.w);
    }
    let a_out = opa_a + ((opa_b * p.w) >> 15u);
    let fac_a = f32(opa_a) / f32(a_out);
    let s = spectral_mix(src_f(src), rgb_f(p), fac_a);
    let af = f32(a_out);
    return vec4<u32>(u32(s.x * af + 0.5), u32(s.y * af + 0.5), u32(s.z * af + 0.5), a_out);
}

fn blend_normal_and_eraser_paint(p: vec4<u32>, mask: u32, src: vec3<u32>, color_a: u32,
                                 opacity: u32) -> vec4<u32> {
    let opa_a = (mask * opacity) >> 15u;
    let opa_b = ONE - opa_a;
    let opa_a2 = (opa_a * color_a) >> 15u;
    let opa_out = opa_a2 + ((opa_b * p.w) >> 15u);
    var rgb = vec3<u32>(0u);
    let spectral_factor = clamp(spectral_blend_factor(f32(p.w) / ONE_F), 0.0, 1.0);
    let additive_factor = 1.0 - spectral_factor;
    if additive_factor != 0.0 {
        rgb = vec3<u32>(
            (opa_a2 * src.x + opa_b * p.x) >> 15u,
            (opa_a2 * src.y + opa_b * p.y) >> 15u,
            (opa_a2 * src.z + opa_b * p.z) >> 15u);
    }
    if spectral_factor != 0.0 && p.w != 0u {
        var fac_a = f32(opa_a) / f32(opa_a + ((opa_b * p.w) >> 15u));
        fac_a *= f32(color_a) / ONE_F;
        let s = spectral_mix(src_f(src), rgb_f(p), fac_a);
        let oo = f32(opa_out);
        rgb = vec3<u32>(
            u32(additive_factor * f32(rgb.x) + spectral_factor * s.x * oo),
            u32(additive_factor * f32(rgb.y) + spectral_factor * s.y * oo),
            u32(additive_factor * f32(rgb.z) + spectral_factor * s.z * oo));
    }
    return vec4<u32>(rgb.x & 0xffffu, rgb.y & 0xffffu, rgb.z & 0xffffu, opa_out & 0xffffu);
}

fn luma(r: f32, g: f32, b: f32) -> f32 {
    return r * (0.2126 * 32768.0) + g * (0.7152 * 32768.0) + b * (0.0722 * 32768.0);
}

// set_rgb16_lum_from_rgb16: the top colour with the bottom's lightness
fn with_lum(top: vec3<u32>, bot: vec3<u32>) -> vec3<u32> {
    let one = 32768;
    let botlum = u32(luma(f32(bot.x), f32(bot.y), f32(bot.z)) / ONE_F) & 0xffffu;
    let toplum = u32(luma(f32(top.x), f32(top.y), f32(top.z)) / ONE_F) & 0xffffu;
    let diff = i32(botlum) - i32(toplum);
    var r = i32(top.x) + diff;
    var g = i32(top.y) + diff;
    var b = i32(top.z) + diff;
    let lum = i32(luma(f32(r), f32(g), f32(b)) / ONE_F);
    let cmin = min(min(r, g), b);
    let cmax = max(max(r, g), b);
    if cmin < 0 {
        r = lum + ((r - lum) * lum) / (lum - cmin);
        g = lum + ((g - lum) * lum) / (lum - cmin);
        b = lum + ((b - lum) * lum) / (lum - cmin);
    }
    if cmax > one {
        r = lum + ((r - lum) * (one - lum)) / (cmax - lum);
        g = lum + ((g - lum) * (one - lum)) / (cmax - lum);
        b = lum + ((b - lum) * (one - lum)) / (cmax - lum);
    }
    return vec3<u32>(u32(r) & 0xffffu, u32(g) & 0xffffu, u32(b) & 0xffffu);
}

fn blend_color(p: vec4<u32>, mask: u32, src: vec3<u32>, opacity: u32) -> vec4<u32> {
    let a = p.w;
    var bot = vec3<u32>(0u);
    if a != 0u {
        bot = vec3<u32>(((ONE * p.x) / a) & 0xffffu, ((ONE * p.y) / a) & 0xffffu,
                        ((ONE * p.z) / a) & 0xffffu);
    }
    let c = with_lum(src, bot);
    let r = (c.x * a) >> 15u;
    let g = (c.y * a) >> 15u;
    let b = (c.z * a) >> 15u;
    let opa_a = (mask * opacity) >> 15u;
    let opa_b = ONE - opa_a;
    return vec4<u32>(
        (opa_a * r + opa_b * p.x) >> 15u,
        (opa_a * g + opa_b * p.y) >> 15u,
        (opa_a * b + opa_b * p.z) >> 15u,
        p.w);
}

fn blend_posterize(p: vec4<u32>, mask: u32, opacity: u32, n: u32) -> vec4<u32> {
    let nf = f32(n);
    let pr = (ONE * u32(floor(f32(p.x) / ONE_F * nf + 0.5))) / n;
    let pg = (ONE * u32(floor(f32(p.y) / ONE_F * nf + 0.5))) / n;
    let pb = (ONE * u32(floor(f32(p.z) / ONE_F * nf + 0.5))) / n;
    let opa_a = (mask * opacity) >> 15u;
    let opa_b = ONE - opa_a;
    return vec4<u32>(
        (opa_a * pr + opa_b * p.x) >> 15u,
        (opa_a * pg + opa_b * p.y) >> 15u,
        (opa_a * pb + opa_b * p.z) >> 15u,
        p.w);
}

// ---- the stroke's texture (`DabStyle::factor`) ----

fn tex_byte(t: u32, x: u32, y: u32) -> f32 {
    let at = tex[1u + t * 3u];
    let w = tex[2u + t * 3u];
    let n = tex[0u];
    let b = at + y * w + x;
    let word = tex[1u + n * 3u + (b >> 2u)];
    return f32((word >> ((b & 3u) * 8u)) & 0xffu);
}

// `Gray::clamp`: bilinear at (u, v) in 0-1 over the picture; 0 outside
fn tex_clamp(t: u32, u: f32, v: f32) -> f32 {
    if !(u >= 0.0 && u <= 1.0 && v >= 0.0 && v <= 1.0) {
        return 0.0;
    }
    let w = i32(tex[2u + t * 3u]);
    let h = i32(tex[3u + t * 3u]);
    let fx = u * f32(w) - 0.5;
    let fy = v * f32(h) - 0.5;
    let x0f = floor(fx);
    let y0f = floor(fy);
    let tx = fx - x0f;
    let ty = fy - y0f;
    let x0 = i32(x0f);
    let y0 = i32(y0f);
    let xa = u32(clamp(x0, 0, w - 1));
    let xb = u32(clamp(x0 + 1, 0, w - 1));
    let ya = u32(clamp(y0, 0, h - 1));
    let yb = u32(clamp(y0 + 1, 0, h - 1));
    // (each texel / 255, as `Gray::at` divides)
    let top = tex_byte(t, xa, ya) / 255.0 * (1.0 - tx) + tex_byte(t, xb, ya) / 255.0 * tx;
    let bottom = tex_byte(t, xa, yb) / 255.0 * (1.0 - tx) + tex_byte(t, xb, yb) / 255.0 * tx;
    return top * (1.0 - ty) + bottom * ty;
}

fn wrap_i(v: i32, n: i32) -> u32 {
    return u32(((v % n) + n) % n);
}

// `Gray::wrap`: bilinear at texel (x, y), the picture repeating
fn tex_wrap(t: u32, x: f32, y: f32) -> f32 {
    let w = i32(tex[2u + t * 3u]);
    let h = i32(tex[3u + t * 3u]);
    let fx = x - 0.5;
    let fy = y - 0.5;
    let x0f = floor(fx);
    let y0f = floor(fy);
    let tx = fx - x0f;
    let ty = fy - y0f;
    let x0 = i32(x0f);
    let y0 = i32(y0f);
    let xa = wrap_i(x0, w);
    let xb = wrap_i(x0 + 1, w);
    let ya = wrap_i(y0, h);
    let yb = wrap_i(y0 + 1, h);
    let top = tex_byte(t, xa, ya) * (1.0 - tx) + tex_byte(t, xb, ya) * tx;
    let bot = tex_byte(t, xa, yb) * (1.0 - tx) + tex_byte(t, xb, yb) * tx;
    return (top * (1.0 - ty) + bot * ty) * (1.0 / 255.0);
}

fn factor(d: u32, x: f32, y: f32) -> f32 {
    var f = 1.0;
    let tip = wd(d, D_TIP);
    if tip != NONE {
        let cs = fd(d, D_TIP_CS);
        let sn = fd(d, D_TIP_SN);
        let r = fd(d, D_TIP_R);
        let dx = x - fd(d, D_X);
        let dy = y - fd(d, D_Y);
        let u = (dx * cs + dy * sn) / r;
        let v = (-dx * sn + dy * cs) * fd(d, D_TIP_ASPECT) / r;
        f *= tex_clamp(tip, (u + 1.0) / 2.0, (v + 1.0) / 2.0);
        if f <= 0.0 {
            return 0.0;
        }
    }
    let dual = wd(d, D_DUAL);
    if dual != NONE {
        var best = 0.0;
        let first = wd(d, D_STAMP_FIRST);
        let n = wd(d, D_STAMP_N);
        for (var k = 0u; k < n; k++) {
            let s = (first + k) * 3u;
            let sr = stamps[s + 2u];
            let u = (x - stamps[s]) / sr;
            let v = (y - stamps[s + 1u]) / sr;
            best = max(best, tex_clamp(dual, (u + 1.0) / 2.0, (v + 1.0) / 2.0));
        }
        f *= best;
        if f <= 0.0 {
            return 0.0;
        }
    }
    let grain = wd(d, D_GRAIN);
    if grain != NONE {
        let s = fd(d, D_GRAIN_SCALE);
        let t = tex_wrap(grain, x / s, y / s);
        f *= 1.0 - fd(d, D_GRAIN_STRENGTH) * (1.0 - t);
    }
    return f;
}

// lerp_px: from a towards b by t, rounded
fn lerp_px(a: vec4<u32>, b: vec4<u32>, t: f32) -> vec4<u32> {
    if t >= 1.0 {
        return b;
    }
    if t <= 0.0 {
        return a;
    }
    let af = vec4<f32>(a);
    let o = clamp(round_half_away(af + (vec4<f32>(b) - af) * t), vec4<f32>(0.0), vec4<f32>(ONE_F));
    return vec4<u32>(o);
}

// Rust's `f32::round` (halves away from zero; WGSL's `round` takes them to even)
fn round_half_away(v: vec4<f32>) -> vec4<f32> {
    return sign(v) * floor(abs(v) + 0.5);
}

// ---- one dab on one pixel ----

fn dab_on(d: u32, p: vec4<u32>, mask: u32) -> vec4<u32> {
    let flags = wd(d, D_FLAGS);
    let src = vec3<u32>(wd(d, D_SRC), wd(d, D_SRC + 1u), wd(d, D_SRC + 2u));
    let color_a = wd(d, D_COLOR_A);
    var q = p;
    if (flags & F_NORMAL) != 0u {
        q = blend_normal(q, mask, src, wd(d, D_OP_NORMAL));
    } else if (flags & F_ERASER) != 0u {
        q = blend_normal_and_eraser(q, mask, src, color_a, wd(d, D_OP_NORMAL));
    }
    if (flags & F_LOCK) != 0u {
        q = blend_lock_alpha(q, mask, src, wd(d, D_OP_LOCK));
    }
    if (flags & F_NORMAL_PAINT) != 0u {
        q = blend_normal_paint(q, mask, src, wd(d, D_OP_NORMAL_PAINT));
    } else if (flags & F_ERASER_PAINT) != 0u {
        q = blend_normal_and_eraser_paint(q, mask, src, color_a, wd(d, D_OP_NORMAL_PAINT));
    }
    if (flags & F_LOCK_PAINT) != 0u {
        q = blend_lock_alpha_paint(q, mask, src, wd(d, D_OP_LOCK_PAINT));
    }
    if (flags & F_COLORIZE) != 0u {
        q = blend_color(q, mask, src, wd(d, D_OP_COLORIZE));
    }
    if (flags & F_POSTERIZE) != 0u {
        q = blend_posterize(q, mask, wd(d, D_OP_POSTERIZE), wd(d, D_POSTERIZE_NUM));
    }
    return q;
}

fn load(slot: u32, i: u32) -> vec4<u32> {
    let b = slot * 8192u + i * 2u;
    let lo = atlas[b];
    let hi = atlas[b + 1u];
    return vec4<u32>(lo & 0xffffu, lo >> 16u, hi & 0xffffu, hi >> 16u);
}

fn store(slot: u32, i: u32, p: vec4<u32>) {
    let b = slot * 8192u + i * 2u;
    atlas[b] = (p.x & 0xffffu) | (p.y << 16u);
    atlas[b + 1u] = (p.z & 0xffffu) | (p.w << 16u);
}

@compute @workgroup_size(64, 4, 1)
fn main(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_id) lid: vec3<u32>) {
    let job = wg.x >> 2u;
    if job >= jobs[0] {
        return;
    }
    let j = 1u + job * 5u;
    let slot = jobs[j];
    let tx = bitcast<i32>(jobs[j + 1u]);
    let ty = bitcast<i32>(jobs[j + 2u]);
    let first = jobs[j + 3u];
    let n = jobs[j + 4u];
    let col = lid.x;
    let band = (wg.x & 3u) * 16u;
    // this invocation's pixels: column `col`, rows band + lid.y + 4k
    var px: array<vec4<u32>, 4>;
    var changed = array<bool, 4>(false, false, false, false);
    for (var k = 0u; k < 4u; k++) {
        px[k] = load(slot, (band + lid.y + 4u * k) * 64u + col);
    }
    let ox = f32(tx * 64);
    let oy = f32(ty * 64);
    for (var e = 0u; e < n; e++) {
        let d = list[first + e];
        let radius = fd(d, D_R);
        // the dab's box in this tile, as `collect_dab_mask` makes it
        let xl = fd(d, D_X) - ox;
        let yl = fd(d, D_Y) - oy;
        let r_fringe = radius + 1.0;
        let x0 = max(i32(floor(xl - r_fringe)), 0);
        let y0 = max(i32(floor(yl - r_fringe)), 0);
        let x1 = min(i32(floor(xl + r_fringe)), 63);
        let y1 = min(i32(floor(yl + r_fringe)), 63);
        let xp = i32(col);
        if xp < x0 || xp > x1 {
            continue;
        }
        let hard = fd(d, D_HARD);
        let aspect = fd(d, D_ASPECT);
        let cs = fd(d, D_CS);
        let sn = fd(d, D_SN);
        let inv_r2 = fd(d, D_INV_R2);
        let aa = fd(d, D_AA);
        let k1 = fd(d, D_K1);
        let k2 = fd(d, D_K2);
        let styled = (wd(d, D_FLAGS) & F_STYLED) != 0u;
        for (var k = 0u; k < 4u; k++) {
            let yp = i32(band + lid.y + 4u * k);
            if yp < y0 || yp > y1 {
                continue;
            }
            var rr: f32;
            if aa >= 0.0 {
                rr = rr_at_aa(f32(xp), f32(yp), xl, yl, aspect, cs, sn, inv_r2, aa);
            } else {
                rr = rr_at(f32(xp), f32(yp), xl, yl, aspect, cs, sn, inv_r2);
            }
            var opa = 0.0;
            if rr <= 1.0 {
                opa = opa_at(rr, hard, k1, k2);
            }
            let mask = u32(opa * ONE_F);
            if mask == 0u {
                continue;
            }
            let before = px[k];
            var q = dab_on(d, before, mask);
            if styled && any(q != before) {
                let f = factor(d, f32(tx * 64 + xp) + 0.5, f32(ty * 64 + yp) + 0.5);
                if f < 0.999 {
                    q = lerp_px(before, q, f);
                }
            }
            px[k] = q;
            changed[k] = true;
        }
    }
    for (var k = 0u; k < 4u; k++) {
        if changed[k] {
            store(slot, (band + lid.y + 4u * k) * 64u + col, px[k]);
        }
    }
}
