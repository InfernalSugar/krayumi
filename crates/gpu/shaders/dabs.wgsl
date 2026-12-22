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
// what the stroke is held inside (a selection, the shape it began in): the canvas's width,
// height, whether it's on, whether it's held in later (1: a feathered selection's stroke,
// painted whole and held in by `lay`'s HOLD jobs), then a byte a pixel (255 in, 0 out)
@group(0) @binding(11) var<storage, read> clip: array<u32>;
// what a clone stroke copies from: tiles across, tiles down, whether there's one, a word
// unused, then each tile's slot (or NONE)
@group(0) @binding(12) var<storage, read> csrc: array<u32>;
// what a Deform step reads before it writes: its area and margin, a pixel each
@group(0) @binding(13) var<storage, read_write> scratch: array<vec4<u32>>;

const ONE: u32 = 32768u;
const ONE_F: f32 = 32768.0;
const NONE: u32 = 0xffffffffu;
const DAB_WORDS: u32 = 46u;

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
// the grain's origin and turn on the canvas, and its mode (u32: 1 subtract)
const D_GRAIN_OX: u32 = 35u;
const D_GRAIN_OY: u32 = 36u;
const D_GRAIN_CS: u32 = 37u;
const D_GRAIN_SN: u32 = 38u;
const D_GRAIN_MODE: u32 = 39u;
// a clone dab's: where it copies from (whole px, i32) and heal's shift (straight sRGB)
const D_CLONE_DX: u32 = 40u;
const D_CLONE_DY: u32 = 41u;
const D_SHIFT: u32 = 42u;
// a smear dab's (bristle): the pixel it reads, smear, the hair's colour (linear)
const D_PICK_X: u32 = 40u;
const D_PICK_Y: u32 = 41u;
const D_PICK_SMEAR: u32 = 42u;
const D_PICK_COLOUR: u32 = 43u;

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
const F_CLONE: u32 = 1024u;
const F_SHIFT: u32 = 2048u;
const F_CLONE_LOCK: u32 = 4096u;
const F_PICK: u32 = 8192u;
const F_WARP: u32 = 16384u;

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
        let dx = x - fd(d, D_GRAIN_OX);
        let dy = y - fd(d, D_GRAIN_OY);
        let cs = fd(d, D_GRAIN_CS);
        let sn = fd(d, D_GRAIN_SN);
        let t = tex_wrap(grain, (dx * cs + dy * sn) / s, (-dx * sn + dy * cs) / s);
        let k = fd(d, D_GRAIN_STRENGTH);
        if wd(d, D_GRAIN_MODE) == 1u {
            f *= clamp(1.0 - 2.0 * k * (1.0 - t), 0.0, 1.0);
        } else {
            f *= 1.0 - k * (1.0 - t);
        }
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
    let src = vec3<u32>(wd(d, D_SRC), wd(d, D_SRC + 1u), wd(d, D_SRC + 2u));
    return dab_on_with(d, p, mask, src, wd(d, D_COLOR_A), wd(d, D_FLAGS),
                       wd(d, D_OP_NORMAL_PAINT));
}

// one dab on one pixel with its colour, alpha, passes and normal paint opacity given (a
// smudging dab's are worked out on the GPU)
fn dab_on_with(d: u32, p: vec4<u32>, mask: u32, src: vec3<u32>, color_a: u32, flags: u32,
               op_np: u32) -> vec4<u32> {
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
        q = blend_normal_paint(q, mask, src, op_np);
    } else if (flags & F_ERASER_PAINT) != 0u {
        q = blend_normal_and_eraser_paint(q, mask, src, color_a, op_np);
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

// how much of a dab's paint lands at canvas pixel (gx, gy): all of it, unless the stroke is
// held inside something (`clip`); off the canvas, none of a held stroke's
fn clip_at(gx: i32, gy: i32) -> f32 {
    if clip[2] == 0u {
        return 1.0;
    }
    let w = i32(clip[0]);
    let h = i32(clip[1]);
    if gx < 0 || gy < 0 || gx >= w || gy >= h {
        return 0.0;
    }
    let i = u32(gy * w + gx);
    let b = (clip[4u + (i >> 2u)] >> ((i & 3u) * 8u)) & 0xffu;
    return f32(b) / 255.0;
}

// `q` (dab paint over `before`) held in at canvas pixel (gx, gy), as `clip_to_selection`
// (not now when the stroke's held in later, whole: see `clip`)
fn held_in(before: vec4<u32>, q: vec4<u32>, gx: i32, gy: i32) -> vec4<u32> {
    if clip[2] == 0u || clip[3] == 1u {
        return q;
    }
    return lerp_px(before, q, clip_at(gx, gy));
}

// ==== clone dabs: the source picture laid over the layer, as `clone_dab` lays it ====

// the clone source's pixel at canvas pixel (gx, gy) (premultiplied; clear off it)
fn clone_at(gx: i32, gy: i32) -> vec4<u32> {
    if csrc[2] == 0u || gx < 0 || gy < 0 {
        return vec4<u32>(0u);
    }
    let tx = gx / 64;
    let ty = gy / 64;
    if tx >= i32(csrc[0]) || ty >= i32(csrc[1]) {
        return vec4<u32>(0u);
    }
    let s = csrc[4u + u32(ty) * csrc[0] + u32(tx)];
    if s == NONE {
        return vec4<u32>(0u);
    }
    return load(s, u32(gy - ty * 64) * 64u + u32(gx - tx * 64));
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        return c / 12.92;
    }
    return pow((c + 0.055) / 1.055, 2.4);
}

fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.0031308 {
        return c * 12.92;
    }
    return 1.055 * pow(c, 1.0 / 2.4) - 0.055;
}

// a premultiplied fix15 pixel as straight sRGB and alpha, as the brush engine's
// `unpremul_srgb` (its table: linear_to_srgb of c × ONE / a, floored)
fn unpremul_srgb(p: vec4<u32>) -> vec4<f32> {
    if p.w == 0u {
        return vec4<f32>(0.0);
    }
    let inv = ONE_F / f32(p.w);
    let ch = vec3<f32>(
        clamp(linear_to_srgb(min(floor(f32(p.x) * inv + 1e-6), ONE_F) / ONE_F), 0.0, 1.0),
        clamp(linear_to_srgb(min(floor(f32(p.y) * inv + 1e-6), ONE_F) / ONE_F), 0.0, 1.0),
        clamp(linear_to_srgb(min(floor(f32(p.z) * inv + 1e-6), ONE_F) / ONE_F), 0.0, 1.0),
    );
    return vec4<f32>(ch, f32(p.w) / ONE_F);
}

// the inverse, as `premul_fix15`
fn premul_fix15(c: vec3<f32>, alpha: f32) -> vec4<u32> {
    let a = clamp(alpha, 0.0, 1.0);
    if a <= 0.0 {
        return vec4<u32>(0u);
    }
    let f = vec3<f32>(
        srgb_to_linear(clamp(c.x, 0.0, 1.0)),
        srgb_to_linear(clamp(c.y, 0.0, 1.0)),
        srgb_to_linear(clamp(c.z, 0.0, 1.0)),
    ) * a * ONE_F;
    return vec4<u32>(vec3<u32>(floor(f + 0.5)), u32(floor(a * ONE_F + 0.5)));
}

// `src` over `dst` at `opacity`, as `merge_pixel` with the normal blend (straight sRGB)
fn merge_normal(dst: vec4<u32>, src: vec4<u32>, opacity: f32) -> vec4<u32> {
    let s = unpremul_srgb(src);
    let a_s = s.w * opacity;
    if a_s <= 0.0 {
        return dst;
    }
    let b = unpremul_srgb(dst);
    let a_o = a_s + b.w * (1.0 - a_s);
    let p = a_s * (1.0 - b.w) * s.xyz + a_s * b.w * s.xyz + (1.0 - a_s) * b.w * b.xyz;
    return premul_fix15(p / a_o, a_o);
}

// clone dab `d` at canvas pixel (gx, gy) over `before`, covering it by `cover` (its solid
// dab's alpha there, fix15)
fn clone_px(d: u32, before: vec4<u32>, cover: u32, gx: i32, gy: i32, styled: bool) -> vec4<u32> {
    var a = f32(cover) / ONE_F;
    if styled {
        a *= factor(d, f32(gx) + 0.5, f32(gy) + 0.5);
        if a <= 0.0 {
            return before;
        }
    }
    let flags = wd(d, D_FLAGS);
    var c = clone_at(
        gx + bitcast<i32>(wd(d, D_CLONE_DX)),
        gy + bitcast<i32>(wd(d, D_CLONE_DY)),
    );
    if c.w == 0u {
        return before;
    }
    if (flags & F_SHIFT) != 0u {
        let u = unpremul_srgb(c);
        let k = vec3<f32>(fd(d, D_SHIFT), fd(d, D_SHIFT + 1u), fd(d, D_SHIFT + 2u));
        c = premul_fix15(u.xyz + k, u.w);
    }
    var q = merge_normal(before, c, a);
    if (flags & F_CLONE_LOCK) != 0u {
        q = premul_fix15(unpremul_srgb(q).xyz, unpremul_srgb(before).w);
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
            if (wd(d, D_FLAGS) & F_CLONE) != 0u {
                // (a clone dab: its solid dab's alpha on a clear pixel is how much it covers)
                let cover = dab_on(d, vec4<u32>(0u), mask).w;
                if cover == 0u {
                    continue;
                }
                var q = clone_px(d, before, cover, tx * 64 + xp, ty * 64 + yp, styled);
                q = held_in(before, q, tx * 64 + xp, ty * 64 + yp);
                if any(q != before) {
                    px[k] = q;
                    changed[k] = true;
                }
                continue;
            }
            var q = dab_on(d, before, mask);
            if styled && any(q != before) {
                let f = factor(d, f32(tx * 64 + xp) + 0.5, f32(ty * 64 + yp) + 0.5);
                if f < 0.999 {
                    q = lerp_px(before, q, f);
                }
            }
            q = held_in(before, q, tx * 64 + xp, ty * 64 + yp);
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

// ==== smudging dabs (`smudge`): one after another, each reading the canvas ====
//
// A stroke whose brush smudges is painted by one workgroup (1024 invocations), dab by dab
// in order: a dab's
// read of the canvas (hokusai's `get_color` or the pigment sampler, the pixels it takes
// listed by the CPU), its pen's bucket (`update_smudge_color`), its colour (`apply_smudge`,
// the colour dynamics), then its pixels, before the next dab reads. As `smudge_colour` in
// crates/brush/src/gpu_dabs.rs (the CPU's own way, checked against the painter's).

// each smudging dab's smudging (SMUDGE_WORDS words, `S_*`)
@group(0) @binding(6) var<storage, read> sops: array<u32>;
// the pixels pigment reads take: tile x, tile y, x | y << 8, mask
@group(0) @binding(7) var<storage, read> samples: array<u32>;
// each pen's bucket and last read: 8 floats
@group(0) @binding(8) var<storage, read_write> buckets: array<f32>;
// [dabs, first dab, tiles across, tiles down, then each tile's slot (or NONE)]
@group(0) @binding(9) var<storage, read> seq: array<u32>;

const SMUDGE_WORDS: u32 = 24u;
const D_SMUDGE: u32 = 34u;
const F_SMUDGE: u32 = 512u;
const S_RESET: u32 = 1u;
const S_UPDATE: u32 = 2u;
const S_SAMPLE: u32 = 4u;
const S_PIGMENT: u32 = 8u;
const S_PAINTS: u32 = 16u;
const S_NORMAL: u32 = 32u;
const S_LOCK: u32 = 64u;
const S_NORMAL_PAINT: u32 = 128u;
const S_LOCK_PAINT: u32 = 256u;

fn so(i: u32, k: u32) -> u32 {
    return sops[i * SMUDGE_WORDS + k];
}
fn sf(i: u32, k: u32) -> f32 {
    return bitcast<f32>(sops[i * SMUDGE_WORDS + k]);
}

fn floor_div(a: i32, b: i32) -> i32 {
    return i32(floor(f32(a) / f32(b)));
}

// the slot of tile (tx, ty) of the source painted (NONE: off the canvas or nothing there);
// a window on an endless page has its first tile at (seq[4], seq[5]) (a sketchbook's, #960)
fn slot_of(tx_page: i32, ty_page: i32) -> u32 {
    let w = i32(seq[2]);
    let h = i32(seq[3]);
    let tx = tx_page - bitcast<i32>(seq[4]);
    let ty = ty_page - bitcast<i32>(seq[5]);
    if tx < 0 || ty < 0 || tx >= w || ty >= h {
        return NONE;
    }
    return seq[6u + u32(ty * w + tx)];
}

// Rust's `rem_euclid` for floats (`%` is C's fmod)
fn rem_e(x: f32, n: f32) -> f32 {
    let r = x - n * trunc(x / n);
    if r < 0.0 {
        return r + n;
    }
    return r;
}

fn rgb_to_hsv(c: vec3<f32>) -> vec3<f32> {
    let mx = max(max(c.x, c.y), c.z);
    let mn = min(min(c.x, c.y), c.z);
    let d = mx - mn;
    var s = 0.0;
    if mx > 0.0 {
        s = d / mx;
    }
    var h = 0.0;
    if d > 0.0 {
        if mx == c.x {
            h = rem_e((c.y - c.z) / d, 6.0) / 6.0;
        } else if mx == c.y {
            h = ((c.z - c.x) / d + 2.0) / 6.0;
        } else {
            h = ((c.x - c.y) / d + 4.0) / 6.0;
        }
    }
    return vec3<f32>(h, s, mx);
}

fn hsv_to_rgb(hsv: vec3<f32>) -> vec3<f32> {
    let h = rem_e(hsv.x, 1.0) * 6.0;
    let i = i32(floor(h));
    let f = h - f32(i);
    let v = hsv.z;
    let p = v * (1.0 - hsv.y);
    let q = v * (1.0 - hsv.y * f);
    let t = v * (1.0 - hsv.y * (1.0 - f));
    switch ((i % 6) + 6) % 6 {
        case 0: { return vec3<f32>(v, t, p); }
        case 1: { return vec3<f32>(q, v, p); }
        case 2: { return vec3<f32>(p, v, t); }
        case 3: { return vec3<f32>(p, q, v); }
        case 4: { return vec3<f32>(t, p, v); }
        default: { return vec3<f32>(v, p, q); }
    }
}

fn rgb_to_hsl(c: vec3<f32>) -> vec3<f32> {
    let mx = max(max(c.x, c.y), c.z);
    let mn = min(min(c.x, c.y), c.z);
    let l = (mx + mn) * 0.5;
    let d = mx - mn;
    var s = 0.0;
    if d > 0.0 {
        if l < 0.5 {
            s = d / (mx + mn);
        } else {
            s = d / (2.0 - mx - mn);
        }
    }
    var h = 0.0;
    if d > 0.0 {
        if mx == c.x {
            h = rem_e((c.y - c.z) / d, 6.0) / 6.0;
        } else if mx == c.y {
            h = ((c.z - c.x) / d + 2.0) / 6.0;
        } else {
            h = ((c.x - c.y) / d + 4.0) / 6.0;
        }
    }
    return vec3<f32>(h, s, l);
}

fn hsl_part(p: f32, q: f32, t0: f32) -> f32 {
    let t = rem_e(t0, 1.0);
    if t < 1.0 / 6.0 {
        return p + (q - p) * 6.0 * t;
    } else if t < 0.5 {
        return q;
    } else if t < 2.0 / 3.0 {
        return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
    }
    return p;
}

fn hsl_to_rgb(hsl: vec3<f32>) -> vec3<f32> {
    if hsl.y <= 0.0 {
        return vec3<f32>(hsl.z);
    }
    var q: f32;
    if hsl.z < 0.5 {
        q = hsl.z * (1.0 + hsl.y);
    } else {
        q = hsl.z + hsl.y - hsl.z * hsl.y;
    }
    let p = 2.0 * hsl.z - q;
    let h = rem_e(hsl.x, 1.0);
    return vec3<f32>(hsl_part(p, q, h + 1.0 / 3.0), hsl_part(p, q, h), hsl_part(p, q, h - 1.0 / 3.0));
}

// hokusai's `spectral::mix_colors` (with the real `powf`, as it uses)
fn mix_colors(a: vec4<f32>, b: vec4<f32>, fac: f32, paint_mode: f32) -> vec4<f32> {
    let opa_a = fac;
    let opa_b = 1.0 - opa_a;
    let out_a = clamp(opa_a * a.w + opa_b * b.w, 0.0, 1.0);
    var sfac_a = 0.0;
    if a.w != 0.0 {
        sfac_a = opa_a * a.w / (a.w + b.w * opa_b);
    }
    let sfac_b = 1.0 - sfac_a;
    var res = vec3<f32>(0.0);
    if paint_mode > 0.0 {
        let offset = 1.0 - WGM_EPSILON;
        let ar = a.x * offset + WGM_EPSILON;
        let ag = a.y * offset + WGM_EPSILON;
        let ab = a.z * offset + WGM_EPSILON;
        let br = b.x * offset + WGM_EPSILON;
        let bg = b.y * offset + WGM_EPSILON;
        let bb = b.z * offset + WGM_EPSILON;
        var t = vec3<f32>(0.0);
        for (var i = 0u; i < 10u; i++) {
            let sa = SPECTRAL_R[i] * ar + SPECTRAL_G[i] * ag + SPECTRAL_B[i] * ab;
            let sb = SPECTRAL_R[i] * br + SPECTRAL_G[i] * bg + SPECTRAL_B[i] * bb;
            let m = pow(sa, sfac_a) * pow(sb, sfac_b);
            t.x += T0[i] * m;
            t.y += T1[i] * m;
            t.z += T2[i] * m;
        }
        res = clamp((t - vec3<f32>(WGM_EPSILON)) / offset, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    if paint_mode < 1.0 {
        let lin = a.xyz * opa_a + b.xyz * opa_b;
        res = res * paint_mode + (1.0 - paint_mode) * lin;
    }
    return vec4<f32>(res, out_a);
}

// a pixel of the source painted (blank where there's nothing)
fn canvas_px(tx: i32, ty: i32, lx: u32, ly: u32) -> vec4<u32> {
    let slot = slot_of(tx, ty);
    if slot == NONE {
        return vec4<u32>(0u);
    }
    return load(slot, ly * 64u + lx);
}

// the workgroup's shared state: the read's sums, the dab worked out
var<workgroup> sum_u: array<atomic<u32>, 5>;
var<workgroup> w_src: vec3<u32>;
var<workgroup> w_color_a: u32;
var<workgroup> w_flags: u32;
var<workgroup> w_op_np: u32;
var<workgroup> w_paint: bool;
var<workgroup> w_read: vec4<f32>;
var<workgroup> w_warp: bool;

// the legacy read (`get_color_default`), every invocation sweeping part of each tile; the
// tile sums (integers) added in floats in tile order, as the CPU does. Only invocation 0's
// result is the read.
fn legacy_read(i: u32, lid: u32) -> vec4<f32> {
    let x = sf(i, 2u);
    let y = sf(i, 3u);
    let radius = sf(i, 4u);
    let inv_r2 = sf(i, 22u);
    let aa = sf(i, 23u);
    let rf = radius + 1.0;
    let tx0 = floor_div(i32(floor(x - rf)), 64);
    let tx1 = floor_div(i32(floor(x + rf)), 64);
    let ty0 = floor_div(i32(floor(y - rf)), 64);
    let ty1 = floor_div(i32(floor(y + rf)), 64);
    var sw = 0.0;
    var sr = 0.0;
    var sg = 0.0;
    var sb = 0.0;
    var sa = 0.0;
    for (var ty = ty0; ty <= ty1; ty++) {
        for (var tx = tx0; tx <= tx1; tx++) {
            if lid < 5u {
                atomicStore(&sum_u[lid], 0u);
            }
            workgroupBarrier();
            let xl = x - f32(tx * 64);
            let yl = y - f32(ty * 64);
            let x0 = max(i32(floor(xl - rf)), 0);
            let y0 = max(i32(floor(yl - rf)), 0);
            let x1 = min(i32(floor(xl + rf)), 63);
            let y1 = min(i32(floor(yl + rf)), 63);
            let slot = slot_of(tx, ty);
            var acc = array<u32, 5>(0u, 0u, 0u, 0u, 0u);
            if x0 <= x1 && y0 <= y1 {
                let w = u32(x1 - x0 + 1);
                let n = w * u32(y1 - y0 + 1);
                for (var k = lid; k < n; k += 1024u) {
                    let xp = x0 + i32(k % w);
                    let yp = y0 + i32(k / w);
                    var rr: f32;
                    if aa >= 0.0 {
                        rr = rr_at_aa(f32(xp), f32(yp), xl, yl, 1.0, 1.0, 0.0, inv_r2, aa);
                    } else {
                        rr = rr_at(f32(xp), f32(yp), xl, yl, 1.0, 1.0, 0.0, inv_r2);
                    }
                    var opa = 0.0;
                    if rr <= 1.0 {
                        opa = opa_at(rr, 0.5, -1.0, 1.0);
                    }
                    let mask = u32(opa * ONE_F);
                    if mask == 0u {
                        continue;
                    }
                    acc[0] += mask;
                    if slot != NONE {
                        let p = load(slot, u32(yp) * 64u + u32(xp));
                        acc[1] += (mask * p.x) >> 15u;
                        acc[2] += (mask * p.y) >> 15u;
                        acc[3] += (mask * p.z) >> 15u;
                        acc[4] += (mask * p.w) >> 15u;
                    }
                }
            }
            for (var c = 0u; c < 5u; c++) {
                if acc[c] != 0u {
                    atomicAdd(&sum_u[c], acc[c]);
                }
            }
            workgroupBarrier();
            sw += f32(atomicLoad(&sum_u[0]));
            sr += f32(atomicLoad(&sum_u[1]));
            sg += f32(atomicLoad(&sum_u[2]));
            sb += f32(atomicLoad(&sum_u[3]));
            sa += f32(atomicLoad(&sum_u[4]));
            workgroupBarrier();
        }
    }
    return legacy_finish(sw, sr, sg, sb, sa);
}

// the legacy read's colour from its sums (as `get_color` ends)
fn legacy_finish(sw: f32, sr: f32, sg: f32, sb: f32, sa_in: f32) -> vec4<f32> {
    if sw <= 0.0 {
        return vec4<f32>(0.0);
    }
    let sa = sa_in / sw;
    let a_out = clamp(sa, 0.0, 1.0);
    if sa > 0.0 {
        return vec4<f32>(clamp(sr / sw / sa, 0.0, 1.0), clamp(sg / sw / sa, 0.0, 1.0),
                         clamp(sb / sw / sa, 0.0, 1.0), a_out);
    }
    return vec4<f32>(0.0, 1.0, 0.0, a_out);
}

// the pigment read (`pigment_mix`) over the pixels the CPU listed, in order
fn pigment_read(i: u32) -> vec4<f32> {
    let paint = sf(i, 7u);
    let first = so(i, 5u);
    let n = so(i, 6u);
    var sum_weight = 0.0;
    var sum_a = 0.0;
    // the spectrum of black (rgb_to_spectral(0, 0, 0))
    var avg: array<f32, 10>;
    for (var k = 0u; k < 10u; k++) {
        avg[k] = (SPECTRAL_R[k] * WGM_EPSILON + SPECTRAL_G[k] * WGM_EPSILON) + SPECTRAL_B[k] * WGM_EPSILON;
    }
    var avg_rgb = vec3<f32>(0.0);
    let offset = 1.0 - WGM_EPSILON;
    for (var k = 0u; k < n; k++) {
        let at = (first + k) * 4u;
        let xy = samples[at + 2u];
        let p = canvas_px(bitcast<i32>(samples[at]), bitcast<i32>(samples[at + 1u]), xy & 0xffu,
                          xy >> 8u);
        let mask = samples[at + 3u];
        let pa = p.w;
        let a = f32(mask) * f32(pa) / 1073741824.0;
        let alpha_sums = a + sum_a;
        sum_weight += f32(mask) / ONE_F;
        var fac_a = 1.0;
        var fac_b = 1.0;
        if alpha_sums > 0.0 {
            fac_a = a / alpha_sums;
            fac_b = 1.0 - fac_a;
        }
        if paint > 0.0 && pa > 0u {
            let r = f32(p.x) / f32(pa) * offset + WGM_EPSILON;
            let g = f32(p.y) / f32(pa) * offset + WGM_EPSILON;
            let b = f32(p.z) / f32(pa) * offset + WGM_EPSILON;
            for (var c = 0u; c < 10u; c++) {
                let sp = SPECTRAL_R[c] * r + SPECTRAL_G[c] * g + SPECTRAL_B[c] * b;
                avg[c] = fastpow(sp, fac_a) * fastpow(avg[c], fac_b);
            }
        }
        if paint < 1.0 && pa > 0u {
            avg_rgb = vec3<f32>(f32(p.x) * fac_a / f32(pa), f32(p.y) * fac_a / f32(pa),
                                f32(p.z) * fac_a / f32(pa)) + avg_rgb * fac_b;
        }
        sum_a += a;
    }
    if sum_weight <= 0.0 {
        return vec4<f32>(0.0);
    }
    sum_a /= sum_weight;
    var t = vec3<f32>(0.0);
    for (var c = 0u; c < 10u; c++) {
        t.x += T0[c] * avg[c];
        t.y += T1[c] * avg[c];
        t.z += T2[c] * avg[c];
    }
    let spec = clamp((t - vec3<f32>(WGM_EPSILON)) / offset, vec3<f32>(0.0), vec3<f32>(1.0));
    let sum = spec * paint + (1.0 - paint) * avg_rgb;
    let a_out = clamp(sum_a, 0.0, 1.0);
    if sum_a > 0.0 {
        return vec4<f32>(clamp(sum, vec3<f32>(0.0), vec3<f32>(1.0)), a_out);
    }
    return vec4<f32>(0.0, 1.0, 0.0, a_out);
}

// the bucket updated and the dab's colour worked out (`smudge_colour`); invocation 0 only.
// Sets the workgroup's dab: whether it paints, its colour, alpha and passes.
fn smudge_dab(d: u32, i: u32, read: vec4<f32>) {
    let flags = so(i, 0u);
    let pen = so(i, 1u) * 8u;
    if (flags & S_RESET) != 0u {
        for (var k = 0u; k < 8u; k++) {
            buckets[pen + k] = 0.0;
        }
    }
    var bucket = vec4<f32>(buckets[pen], buckets[pen + 1u], buckets[pen + 2u], buckets[pen + 3u]);
    var prev = vec4<f32>(buckets[pen + 4u], buckets[pen + 5u], buckets[pen + 6u], buckets[pen + 7u]);
    w_paint = (flags & S_PAINTS) != 0u;
    let paint_mode = sf(i, 10u);
    if (flags & S_UPDATE) != 0u {
        var s = prev;
        if (flags & S_SAMPLE) != 0u {
            let lim = sf(i, 9u);
            if (lim > 0.0 && read.w < lim) || (lim < 0.0 && read.w > -lim) {
                w_paint = false;
                return;
            }
            prev = read;
            s = read;
        }
        let fac = sf(i, 8u);
        if paint_mode > 0.0 {
            if s.w > 0.01 {
                bucket = mix_colors(bucket, s, fac, paint_mode);
            } else {
                bucket.w = (bucket.w + s.w) * 0.5;
            }
        } else {
            let fac_new = (1.0 - fac) * s.w;
            bucket = vec4<f32>(bucket.xyz * fac + s.xyz * fac_new,
                               clamp(bucket.w * fac + (1.0 - fac) * s.w, 0.0, 1.0));
        }
        for (var k = 0u; k < 4u; k++) {
            buckets[pen + k] = bucket[k];
            buckets[pen + 4u + k] = prev[k];
        }
    }
    // apply_smudge
    let amt = clamp(sf(i, 11u), 0.0, 1.0);
    let base = vec3<f32>(sf(i, 12u), sf(i, 13u), sf(i, 14u));
    let tgt = clamp((1.0 - amt) + amt * bucket.w, 0.0, 1.0);
    var c = base;
    if !(amt <= 0.0 || tgt <= 0.0) {
        if paint_mode > 0.0 {
            let m = mix_colors(bucket, vec4<f32>(base, 1.0), amt, paint_mode);
            c = clamp(m.xyz, vec3<f32>(0.0), vec3<f32>(1.0));
        } else {
            let k = 1.0 - amt;
            c = clamp((amt * bucket.xyz + k * base) / tgt, vec3<f32>(0.0), vec3<f32>(1.0));
        }
    }
    // the colour dynamics
    let dh = sf(i, 15u);
    let dhsv_s = sf(i, 16u);
    let dv = sf(i, 17u);
    let dl = sf(i, 18u);
    let dhsl_s = sf(i, 19u);
    if dh != 0.0 || dhsv_s != 0.0 || dv != 0.0 {
        var hsv = rgb_to_hsv(c);
        hsv.x = rem_e(hsv.x + dh, 1.0);
        hsv.y = clamp(hsv.y + hsv.y * hsv.z * dhsv_s, 0.0, 1.0);
        hsv.z = clamp(hsv.z + dv, 0.0, 1.0);
        c = hsv_to_rgb(hsv);
    }
    if dl != 0.0 || dhsl_s != 0.0 {
        var hsl = rgb_to_hsl(c);
        hsl.z = clamp(hsl.z + dl, 0.0, 1.0);
        let edge = min(abs(1.0 - hsl.z), abs(hsl.z));
        hsl.y = clamp(hsl.y + hsl.y * edge * 2.0 * dhsl_s, 0.0, 1.0);
        c = hsl_to_rgb(hsl);
    }
    let alpha = clamp(tgt * (1.0 - sf(i, 20u)), 0.0, 1.0);
    // as `draw_dab_default` takes the colour and alpha, and picks the passes
    let cc = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    w_src = vec3<u32>(u32(cc.x * ONE_F), u32(cc.y * ONE_F), u32(cc.z * ONE_F));
    w_color_a = u32(alpha * ONE_F);
    var f = wd(d, D_FLAGS);
    if (flags & S_NORMAL) != 0u {
        if alpha == 1.0 {
            f |= F_NORMAL;
        } else {
            f |= F_ERASER;
        }
    }
    if (flags & S_LOCK) != 0u && alpha != 0.0 {
        f |= F_LOCK;
    }
    w_op_np = so(i, 21u);
    if (flags & S_NORMAL_PAINT) != 0u {
        if alpha == 1.0 {
            f |= F_NORMAL_PAINT;
            w_op_np = max(w_op_np, 150u);
        } else {
            f |= F_ERASER_PAINT;
        }
    }
    if (flags & S_LOCK_PAINT) != 0u && alpha != 0.0 {
        f |= F_LOCK_PAINT;
    }
    w_flags = f;
}


// the pixels a dab's box holds (as the paint passes sweep it)
fn dab_pixels(d: u32) -> u32 {
    let x = fd(d, D_X);
    let y = fd(d, D_Y);
    let rf = fd(d, D_R) + 1.0;
    let w = u32(i32(floor(x + rf)) - i32(floor(x - rf)) + 1);
    return w * u32(i32(floor(y + rf)) - i32(floor(y - rf)) + 1);
}

// pixel `k` of smudging-pass dab `d`'s box painted with its colour, alpha and passes
fn smudge_paint_px(d: u32, k: u32, src: vec3<u32>, color_a: u32, flags: u32, op_np: u32) {
    let x = fd(d, D_X);
    let y = fd(d, D_Y);
    let radius = fd(d, D_R);
    let rf = radius + 1.0;
    let gx0 = i32(floor(x - rf));
    let gy0 = i32(floor(y - rf));
    let gx1 = i32(floor(x + rf));
    let gy1 = i32(floor(y + rf));
    let w = u32(gx1 - gx0 + 1);
    let np = w * u32(gy1 - gy0 + 1);
    let hard = fd(d, D_HARD);
    let aspect = fd(d, D_ASPECT);
    let cs = fd(d, D_CS);
    let sn = fd(d, D_SN);
    let inv_r2 = fd(d, D_INV_R2);
    let aa = fd(d, D_AA);
    let k1 = fd(d, D_K1);
    let k2 = fd(d, D_K2);
    let styled = (flags & F_STYLED) != 0u;
    if k >= np {
        return;
    }
    let gx = gx0 + i32(k % w);
    let gy = gy0 + i32(k / w);
    let tx = floor_div(gx, 64);
    let ty = floor_div(gy, 64);
    let slot = slot_of(tx, ty);
    if slot == NONE {
        return;
    }
    // in the tile, as `collect_dab_mask` boxes the dab there
    let xl = x - f32(tx * 64);
    let yl = y - f32(ty * 64);
    let xp = gx - tx * 64;
    let yp = gy - ty * 64;
    if xp < max(i32(floor(xl - rf)), 0) || xp > min(i32(floor(xl + rf)), 63)
        || yp < max(i32(floor(yl - rf)), 0) || yp > min(i32(floor(yl + rf)), 63) {
        return;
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
        return;
    }
    let at = u32(yp) * 64u + u32(xp);
    let before = load(slot, at);
    var q = dab_on_with(d, before, mask, src, color_a, flags, op_np);
    if styled && any(q != before) {
        let f = factor(d, f32(gx) + 0.5, f32(gy) + 0.5);
        if f < 0.999 {
            q = lerp_px(before, q, f);
        }
    }
    q = held_in(before, q, gx, gy);
    if any(q != before) {
        store(slot, at, q);
    }
}

// the paint at canvas pixel (gx, gy) as the GPU has it now (premultiplied; none: clear)
fn paint_at(gx: i32, gy: i32) -> vec4<u32> {
    let tx = floor_div(gx, 64);
    let ty = floor_div(gy, 64);
    return canvas_px(tx, ty, u32(gx - tx * 64), u32(gy - ty * 64));
}

// a smear dab's colour: the hair's, leaning to the paint under it, as the bristle engine's
// `Pick::colour_over`
fn pick_colour(d: u32) -> vec3<u32> {
    let u = vec4<f32>(paint_at(bitcast<i32>(wd(d, D_PICK_X)), bitcast<i32>(wd(d, D_PICK_Y))));
    var c = vec3<f32>(fd(d, D_PICK_COLOUR), fd(d, D_PICK_COLOUR + 1u), fd(d, D_PICK_COLOUR + 2u));
    if u.w > 0.0 {
        let k = fd(d, D_PICK_SMEAR) * (u.w / 32768.0);
        c = c * (1.0 - k) + u.xyz / u.w * k;
    }
    let cc = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    return vec3<u32>(u32(cc.x * ONE_F), u32(cc.y * ONE_F), u32(cc.z * ONE_F));
}

// ==== Deform steps (`warp`): the paint around a point moved, as the engine's `deform` ====
// Every invocation copies part of the step's area and margin first, then writes part of the
// moved paint from that copy (bilinear, in floats, rounded).
// A Deform step's geometry: its centre, radius, mode, strength, direction and step; the
// area it writes (x0..=x1, y0..=y1) and the copy it reads (sx0, sy0, sw × sh: the area and
// its margin).
struct WarpBox {
    c: vec2<f32>,
    r: f32,
    mode: u32,
    strength: f32,
    dir: vec2<f32>,
    step: f32,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    sx0: i32,
    sy0: i32,
    sw: i32,
    sh: i32,
}

fn warp_box(i: u32) -> WarpBox {
    var b: WarpBox;
    b.c = vec2<f32>(sf(i, 2u), sf(i, 3u));
    b.r = sf(i, 4u);
    b.mode = so(i, 5u);
    b.strength = sf(i, 6u);
    b.dir = vec2<f32>(sf(i, 7u), sf(i, 8u));
    b.step = sf(i, 9u);
    let m = i32(so(i, 10u));
    b.x0 = i32(floor(b.c.x - b.r));
    b.y0 = i32(floor(b.c.y - b.r));
    b.x1 = i32(ceil(b.c.x + b.r));
    b.y1 = i32(ceil(b.c.y + b.r));
    b.sx0 = b.x0 - m;
    b.sy0 = b.y0 - m;
    b.sw = b.x1 - b.x0 + 1 + 2 * m;
    b.sh = b.y1 - b.y0 + 1 + 2 * m;
    return b;
}

// how many pixels the copy has, and the area written
fn warp_copy_n(b: WarpBox) -> u32 {
    return u32(b.sw * b.sh);
}

fn warp_write_n(b: WarpBox) -> u32 {
    return u32((b.x1 - b.x0 + 1) * (b.y1 - b.y0 + 1));
}

// the copy's pixel k
fn warp_copy_px(b: WarpBox, k: u32) {
    scratch[k] = paint_at(b.sx0 + i32(k % u32(b.sw)), b.sy0 + i32(k / u32(b.sw)));
}

// the area's pixel k, moved, from the copy
fn warp_write_px(b: WarpBox, k: u32) {
    let w = b.x1 - b.x0 + 1;
    let x = b.x0 + i32(k % u32(w));
    let y = b.y0 + i32(k / u32(w));
    let c = b.c;
    let r = b.r;
    let q = vec2<f32>(f32(x) + 0.5, f32(y) + 0.5);
    let v = q - c;
    let dist = length(v);
    if dist >= r {
        return;
    }
    let u = 1.0 - (dist / r) * (dist / r);
    let kk = b.strength * u * u;
    var fp: vec2<f32>;
    if b.mode == 0u {
        fp = q - b.dir * b.step * 1.2 * kk;
    } else if b.mode == 1u {
        fp = c + v * (1.0 - 0.12 * kk);
    } else if b.mode == 2u {
        fp = c + v * (1.0 + 0.12 * kk);
    } else if b.mode == 3u {
        let a = -0.25 * kk;
        let sa = sin(a);
        let ca = cos(a);
        fp = c + vec2<f32>(v.x * ca - v.y * sa, v.x * sa + v.y * ca);
    } else {
        // smear: the paint a step behind, blended in below
        fp = q - b.dir * b.step;
    }
    // bilinear over the copy
    let sw = b.sw;
    let sh = b.sh;
    let g = fp - vec2<f32>(f32(b.sx0), f32(b.sy0)) - 0.5;
    let ix = floor(g.x);
    let iy = floor(g.y);
    let ax = g.x - ix;
    let ay = g.y - iy;
    let p00 = warp_src(ix, iy, sw, sh);
    let p10 = warp_src(ix + 1.0, iy, sw, sh);
    let p01 = warp_src(ix, iy + 1.0, sw, sh);
    let p11 = warp_src(ix + 1.0, iy + 1.0, sw, sh);
    let top = p00 + (p10 - p00) * ax;
    let bot = p01 + (p11 - p01) * ax;
    var o = top + (bot - top) * ay;
    let here = vec4<f32>(scratch[u32((y - b.sy0) * sw + (x - b.sx0))]);
    if b.mode == 4u {
        // (nothing from behind, as past the canvas's edge: nothing carried in)
        if o.a <= 0.0 {
            return;
        }
        // blended over what's here, most in the middle, as the engine's `deform`
        o = here + (o - here) * min(kk, 1.0);
    }
    if all(o == here) {
        return;
    }
    let tx = floor_div(x, 64);
    let ty = floor_div(y, 64);
    let slot = slot_of(tx, ty);
    if slot == NONE {
        return;
    }
    let px = vec4<u32>(clamp(floor(o + 0.5), vec4<f32>(0.0), vec4<f32>(32768.0)));
    store(slot, u32(y - ty * 64) * 64u + u32(x - tx * 64), px);
}

fn warp(i: u32, lid: u32) {
    let b = warp_box(i);
    let ns = warp_copy_n(b);
    for (var k = lid; k < ns; k += 1024u) {
        warp_copy_px(b, k);
    }
    storageBarrier();
    workgroupBarrier();
    let np = warp_write_n(b);
    for (var k = lid; k < np; k += 1024u) {
        warp_write_px(b, k);
    }
}

// the copied paint at (x, y) of the copy (clear outside it)
fn warp_src(x: f32, y: f32, sw: i32, sh: i32) -> vec4<f32> {
    let xi = i32(x);
    let yi = i32(y);
    if x < 0.0 || y < 0.0 || xi >= sw || yi >= sh {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(scratch[u32(yi * sw + xi)]);
}

@compute @workgroup_size(1024, 1, 1)
fn smudge(@builtin(local_invocation_index) lid: u32) {
    let n = seq[0];
    let first = seq[1];
    for (var e = 0u; e < n; e++) {
        let d = first + e;
        let fl = wd(d, D_FLAGS);
        let i = wd(d, D_SMUDGE);
        let warps = (fl & F_WARP) != 0u && i != NONE;
        let smudges = (fl & F_SMUDGE) != 0u && i != NONE && !warps;
        // (a Deform step: every invocation moves part of the paint)
        if lid == 0u {
            w_warp = warps;
        }
        workgroupBarrier();
        if workgroupUniformLoad(&w_warp) {
            warp(i, lid);
            storageBarrier();
            workgroupBarrier();
            continue;
        }
        // the read: the legacy one swept by all, the pigment one by invocation 0
        var read = vec4<f32>(0.0);
        if smudges && (so(i, 0u) & (S_UPDATE | S_SAMPLE)) == (S_UPDATE | S_SAMPLE) {
            if (so(i, 0u) & S_PIGMENT) != 0u {
                if lid == 0u {
                    read = pigment_read(i);
                }
            } else {
                read = legacy_read(i, lid);
            }
        }
        if lid == 0u {
            if smudges {
                smudge_dab(d, i, read);
            } else {
                w_paint = true;
                w_src = vec3<u32>(wd(d, D_SRC), wd(d, D_SRC + 1u), wd(d, D_SRC + 2u));
                // (a smear dab: its colour from the paint under it, now)
                if (fl & F_PICK) != 0u {
                    w_src = pick_colour(d);
                }
                w_color_a = wd(d, D_COLOR_A);
                w_flags = fl;
                w_op_np = wd(d, D_OP_NORMAL_PAINT);
            }
        }
        workgroupBarrier();
        let paints = workgroupUniformLoad(&w_paint);
        if paints {
            let src = w_src;
            let color_a = w_color_a;
            let flags = w_flags;
            let op_np = w_op_np;
            let np = dab_pixels(d);
            for (var k = lid; k < np; k += 1024u) {
                smudge_paint_px(d, k, src, color_a, flags, op_np);
            }
        }
        storageBarrier();
        workgroupBarrier();
    }
}

// ==== wide smudging dabs: one dab at a time over the whole GPU ====
//
// The `smudge` pass paints a stroke on one workgroup: a big dab (hundreds of pixels across)
// is a long loop on one core. For those, each dab is three dispatches, in order: its read,
// one workgroup per tile under it (each tile's sums whole numbers, so the order they're
// added in doesn't matter, as the `smudge` pass's); `wide_dab`, which adds the tiles' sums
// in the `smudge` pass's order and works the dab's colour out; then its pixels, over as
// many workgroups as it needs.

// [0..8): the dab's paint (paints, src x3, alpha, flags, op_np); [8..13): a big read's sums
// added (`wide_sum`), [13]: 1 when they are; then 5 sums per read tile
@group(0) @binding(10) var<storage, read_write> wide_buf: array<atomic<u32>>;

const WIDE_SUMS: u32 = 16u;

// Which dab the wide passes are on: each pass is dispatched with it as its base workgroup's z
// (vkCmdDispatchBase), set at each entry point (#961: no buffer written, and waited for,
// before each dab's passes)
var<private> wide_k: u32;

fn wide_d() -> u32 {
    return wide_k;
}

@compute @workgroup_size(256, 1, 1)
fn wide_read(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
    wide_k = wg.z;
    let i = wd(wide_d(), D_SMUDGE);
    let x = sf(i, 2u);
    let y = sf(i, 3u);
    let radius = sf(i, 4u);
    let inv_r2 = sf(i, 22u);
    let aa = sf(i, 23u);
    let rf = radius + 1.0;
    let t = wg.x;
    // (the read's tiles, as the host counts them: `read_box`)
    let tx0 = floor_div(i32(floor(x - rf)), 64);
    let ty0 = floor_div(i32(floor(y - rf)), 64);
    let ntx = u32(floor_div(i32(floor(x + rf)), 64) - tx0 + 1);
    let tx = tx0 + i32(t % ntx);
    let ty = ty0 + i32(t / ntx);
    let xl = x - f32(tx * 64);
    let yl = y - f32(ty * 64);
    let x0 = max(i32(floor(xl - rf)), 0);
    let y0 = max(i32(floor(yl - rf)), 0);
    let x1 = min(i32(floor(xl + rf)), 63);
    let y1 = min(i32(floor(yl + rf)), 63);
    if x0 > x1 || y0 > y1 {
        return;
    }
    let slot = slot_of(tx, ty);
    var acc = array<u32, 5>(0u, 0u, 0u, 0u, 0u);
    let w = u32(x1 - x0 + 1);
    let n = w * u32(y1 - y0 + 1);
    for (var k = lid; k < n; k += 256u) {
        let xp = x0 + i32(k % w);
        let yp = y0 + i32(k / w);
        var rr: f32;
        if aa >= 0.0 {
            rr = rr_at_aa(f32(xp), f32(yp), xl, yl, 1.0, 1.0, 0.0, inv_r2, aa);
        } else {
            rr = rr_at(f32(xp), f32(yp), xl, yl, 1.0, 1.0, 0.0, inv_r2);
        }
        var opa = 0.0;
        if rr <= 1.0 {
            opa = opa_at(rr, 0.5, -1.0, 1.0);
        }
        let mask = u32(opa * ONE_F);
        if mask == 0u {
            continue;
        }
        acc[0] += mask;
        if slot != NONE {
            let p = load(slot, u32(yp) * 64u + u32(xp));
            acc[1] += (mask * p.x) >> 15u;
            acc[2] += (mask * p.y) >> 15u;
            acc[3] += (mask * p.z) >> 15u;
            acc[4] += (mask * p.w) >> 15u;
        }
    }
    for (var c = 0u; c < 5u; c++) {
        if acc[c] != 0u {
            atomicAdd(&wide_buf[WIDE_SUMS + t * 5u + c], acc[c]);
        }
    }
}

// A big read's tiles' sums are added by `wide_sum` first, if the host dispatched it (each sum
// a trip to memory: on one invocation, most of a big smudging dab's time, #961): it says so
// in word 13; otherwise `wide_dab` adds them itself.
// `wide_sum`: fetched side by side into the workgroup, this many tiles at a time
const WIDE_CHUNK: u32 = 512u;
var<workgroup> wide_sums: array<u32, 2560>;
var<workgroup> wide_n: u32;

// The legacy read's tiles, as the host counts them (`read_box`): across, and in all.
fn wide_tiles(i: u32) -> vec2<u32> {
    let x = sf(i, 2u);
    let y = sf(i, 3u);
    let rf = sf(i, 4u) + 1.0;
    let ntx = u32(floor_div(i32(floor(x + rf)), 64) - floor_div(i32(floor(x - rf)), 64) + 1);
    let nty = u32(floor_div(i32(floor(y + rf)), 64) - floor_div(i32(floor(y - rf)), 64) + 1);
    return vec2<u32>(ntx, ntx * nty);
}

// A big read's tiles' sums added (only dispatched for one): fetched side by side, added on
// the one invocation in the same order as `wide_dab` adds them, left in words 8..12 (bits of
// f32) for `wide_dab`
@compute @workgroup_size(64, 1, 1)
fn wide_sum(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
    wide_k = wg.z;
    if lid == 0u {
        wide_n = wide_tiles(wd(wide_d(), D_SMUDGE)).y;
    }
    let n = workgroupUniformLoad(&wide_n);
    var sums = array<f32, 5>(0.0, 0.0, 0.0, 0.0, 0.0);
    for (var base = 0u; base < n; base += WIDE_CHUNK) {
        let m = min(WIDE_CHUNK, n - base);
        for (var k = lid; k < m * 5u; k += 64u) {
            let at = WIDE_SUMS + base * 5u + k;
            wide_sums[k] = atomicLoad(&wide_buf[at]);
            atomicStore(&wide_buf[at], 0u);
        }
        workgroupBarrier();
        if lid == 0u {
            for (var t = 0u; t < m; t++) {
                for (var c = 0u; c < 5u; c++) {
                    sums[c] += f32(wide_sums[t * 5u + c]);
                }
            }
        }
        workgroupBarrier();
    }
    if lid == 0u {
        for (var c = 0u; c < 5u; c++) {
            atomicStore(&wide_buf[8u + c], bitcast<u32>(sums[c]));
        }
        atomicStore(&wide_buf[13], 1u);
    }
}

@compute @workgroup_size(1, 1, 1)
fn wide_dab(@builtin(workgroup_id) wg: vec3<u32>) {
    wide_k = wg.z;
    let d = wide_d();
    let fl = wd(d, D_FLAGS);
    let i = wd(d, D_SMUDGE);
    let smudges = (fl & F_SMUDGE) != 0u && i != NONE;
    var read = vec4<f32>(0.0);
    if smudges && (so(i, 0u) & (S_UPDATE | S_SAMPLE)) == (S_UPDATE | S_SAMPLE) {
        if (so(i, 0u) & S_PIGMENT) != 0u {
            read = pigment_read(i);
        } else {
            // the tiles' sums added as the `smudge` pass adds them: row by row, as floats
            let n = wide_tiles(i).y;
            var sums = array<f32, 5>(0.0, 0.0, 0.0, 0.0, 0.0);
            if atomicExchange(&wide_buf[13], 0u) == 1u {
                for (var c = 0u; c < 5u; c++) {
                    sums[c] = bitcast<f32>(atomicLoad(&wide_buf[8u + c]));
                }
            } else {
                for (var t = 0u; t < n; t++) {
                    for (var c = 0u; c < 5u; c++) {
                        let at = WIDE_SUMS + t * 5u + c;
                        sums[c] += f32(atomicLoad(&wide_buf[at]));
                        atomicStore(&wide_buf[at], 0u);
                    }
                }
            }
            read = legacy_finish(sums[0], sums[1], sums[2], sums[3], sums[4]);
        }
    }
    if smudges {
        smudge_dab(d, i, read);
    } else {
        w_paint = true;
        w_src = vec3<u32>(wd(d, D_SRC), wd(d, D_SRC + 1u), wd(d, D_SRC + 2u));
        // (a smear dab: its colour from the paint under it, now, #961)
        if (fl & F_PICK) != 0u {
            w_src = pick_colour(d);
        }
        w_color_a = wd(d, D_COLOR_A);
        w_flags = fl;
        w_op_np = wd(d, D_OP_NORMAL_PAINT);
    }
    atomicStore(&wide_buf[0], u32(w_paint));
    atomicStore(&wide_buf[1], w_src.x);
    atomicStore(&wide_buf[2], w_src.y);
    atomicStore(&wide_buf[3], w_src.z);
    atomicStore(&wide_buf[4], w_color_a);
    atomicStore(&wide_buf[5], w_flags);
    atomicStore(&wide_buf[6], w_op_np);
}

@compute @workgroup_size(256, 1, 1)
fn wide_paint(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(workgroup_id) wg: vec3<u32>) {
    wide_k = wg.z;
    if atomicLoad(&wide_buf[0]) == 0u {
        return;
    }
    let src = vec3<u32>(atomicLoad(&wide_buf[1]), atomicLoad(&wide_buf[2]), atomicLoad(&wide_buf[3]));
    smudge_paint_px(wide_d(), gid.x, src, atomicLoad(&wide_buf[4]), atomicLoad(&wide_buf[5]),
                    atomicLoad(&wide_buf[6]));
}

// A wide Deform step (#961): its copy over the whole GPU, then (the next dispatch) its moved
// paint, as the `smudge` pass's `warp` does them on one workgroup.
@compute @workgroup_size(256, 1, 1)
fn wide_warp_copy(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(workgroup_id) wg: vec3<u32>) {
    wide_k = wg.z;
    let b = warp_box(wd(wide_d(), D_SMUDGE));
    if gid.x < warp_copy_n(b) {
        warp_copy_px(b, gid.x);
    }
}

@compute @workgroup_size(256, 1, 1)
fn wide_warp_write(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(workgroup_id) wg: vec3<u32>) {
    wide_k = wg.z;
    let b = warp_box(wd(wide_d(), D_SMUDGE));
    if gid.x < warp_write_n(b) {
        warp_write_px(b, gid.x);
    }
}


// ==== blend strokes (`lay`): the stroke's buffer laid over the layer as it was before it ====
// As the brush engine's `blend_paint_end`: a dual brush's mask thins the buffer first; where
// it has paint, `merge_pixel` in the stroke's mode at the glaze's opacity (straight sRGB), the
// layer's own alpha kept under alpha lock; elsewhere the layer as it was.

// the jobs: how many, the mode, the opacity (f32), flags (1: alpha lock; the dual mode
// << 1: 0 none, 1 multiply, 2 subtract, 3 hard), then each tile's slots: out, buffer,
// before, dual mask (NONE: nothing there)
@group(0) @binding(14) var<storage, read> lays: array<u32>;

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


// how much of the buffer a dual brush's coverage `m` lets through, as `DualMode::through`
fn dual_through(mode: u32, m: f32) -> f32 {
    if mode == 1u {
        return m;
    }
    if mode == 2u {
        return 1.0 - m;
    }
    return clamp((m - 0.2) / 0.2, 0.0, 1.0);
}

// `src` over `dst` at `opacity` in blend mode `mode`, as `merge_pixel`
fn merge_mode(dst: vec4<u32>, src: vec4<u32>, opacity: f32, mode: u32) -> vec4<u32> {
    let s = unpremul_srgb(src);
    let a_s = s.w * opacity;
    if a_s <= 0.0 {
        return dst;
    }
    let b = unpremul_srgb(dst);
    let a_o = a_s + b.w * (1.0 - a_s);
    let mixed = mix3(mode, b.xyz, s.xyz);
    let p = a_s * (1.0 - b.w) * s.xyz + a_s * b.w * mixed + (1.0 - a_s) * b.w * b.xyz;
    return premul_fix15(p / a_o, a_o);
}

// `p` with alpha `a` (its colour scaled to it), as the brush engine's `with_alpha`
fn with_alpha(p: vec4<u32>, a: u32) -> vec4<u32> {
    if a == 0u || p.w == 0u {
        return vec4<u32>(0u);
    }
    let k = f32(a) / f32(p.w);
    let c = min(vec3<u32>(floor(vec3<f32>(p.xyz) * k + 0.5)), vec3<u32>(a));
    return vec4<u32>(c, a);
}

// `lay`'s flag for HOLD jobs (see there)
const LAY_HOLD: u32 = 0x80000000u;

@compute @workgroup_size(256, 1, 1)
fn lay(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
    let job = wg.x / 16u;
    if job >= lays[0] {
        return;
    }
    let i = (wg.x % 16u) * 256u + lid;
    let mode = lays[1];
    let cap = bitcast<f32>(lays[2]);
    let flags = lays[3];
    let at = 4u + job * 4u;
    let out = lays[at];
    let buf = lays[at + 1u];
    let bef = lays[at + 2u];
    let dual = lays[at + 3u];
    var s = vec4<u32>(0u);
    if buf != NONE {
        s = load(buf, i);
    }
    // a HOLD job: a feathered selection's stroke, painted whole (`buf`), held in over the
    // layer as it began (`bef`), as the brush engine's `clip_to_selection` holds it: the
    // tile's place is in the last word (x, y: 16 bits each, signed)
    if (flags & LAY_HOLD) != 0u {
        var o = vec4<u32>(0u);
        if bef != NONE {
            o = load(bef, i);
        }
        let tx = i32(dual << 16u) >> 16u;
        let ty = i32(dual) >> 16u;
        let gx = tx * 64 + i32(i % 64u);
        let gy = ty * 64 + i32(i / 64u);
        store(out, i, lerp_px(o, s, clip_at(gx, gy)));
        return;
    }
    let dm = flags >> 1u;
    if dm != 0u {
        var m = 0.0;
        if dual != NONE {
            m = f32(load(dual, i).w) / 32768.0;
        }
        let k = dual_through(dm, min(m, 1.0));
        s = vec4<u32>(floor(vec4<f32>(s) * k + 0.5));
    }
    var o = vec4<u32>(0u);
    if bef != NONE {
        o = load(bef, i);
    }
    var r = o;
    if s.w != 0u {
        r = merge_mode(o, s, cap, mode);
        if (flags & 1u) != 0u {
            r = with_alpha(r, o.w);
        }
    }
    store(out, i, r);
}
