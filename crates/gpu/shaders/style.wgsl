// A layer's style made on the GPU (`Styler`, src/style.rs): its stroke, drop shadow and
// outer glow, as the brush engine's `style::render_band` makes them (crates/brush/src/
// style.rs), step by step in the same arithmetic: the paint's coverage (its mask applied)
// in a window around the tiles made, the exact distance to the paint's edge (Felzenszwalb
// & Huttenlocher, a pass along each row then each column), three box blurs, then each pixel
// laid bottom to top (shadow, glow, the stroke under the paint, the paint, the stroke over it).
//
// The passes, in order (`pass` in the job): 0 coverage; 1 the distances' seeds; 2 the
// distances along rows; 3 along columns; 4 the stroke and the body the blurs start from;
// 5 a blur along rows; 6 along columns; 7 the tiles made.

@group(0) @binding(0) var<storage, read_write> atlas: array<u32>;
@group(0) @binding(1) var<storage, read> job: array<u32>;
// planes of the window, ww × wh floats each: 0 coverage, 1 under (squared distance, then the
// stroke under the paint), 2 over (likewise, over it), 3 the shadow, 4 the glow
@group(0) @binding(2) var<storage, read_write> planes: array<f32>;
// each line's working room for the distances and the blurs
@group(0) @binding(3) var<storage, read_write> scratch: array<u32>;

// which pass, and the plane a blur pass works on
struct Pass {
    step: u32,
    plane: u32,
}
var<immediate> pc: Pass;

const ONE: u32 = 32768u;
const ONE_F: f32 = 32768.0;
const NONE: u32 = 0xffffffffu;
const FAR: f32 = 1e20;

// the job's words (see `Styler::run`)
const J_WX0: u32 = 0u;
const J_WY0: u32 = 1u;
const J_WW: u32 = 2u;
const J_WH: u32 = 3u;
const J_WTX0: u32 = 4u;
const J_WTY0: u32 = 5u;
const J_WTW: u32 = 6u;
const J_WTH: u32 = 7u;
const J_OTX0: u32 = 8u;
const J_OTY0: u32 = 9u;
const J_OTW: u32 = 10u;
const J_OTH: u32 = 11u;
const J_FLAGS: u32 = 12u;
const J_OUT_W: u32 = 13u;
const J_IN_W: u32 = 14u;
const J_STROKE_OP: u32 = 15u;
const J_STROKE_C: u32 = 16u;
const J_SHADOW_C: u32 = 19u;
const J_SHADOW_OP: u32 = 22u;
const J_SHADOW_R: u32 = 23u;
const J_SHADOW_X: u32 = 24u;
const J_SHADOW_Y: u32 = 25u;
const J_GLOW_C: u32 = 26u;
const J_GLOW_R: u32 = 29u;
const J_GLOW_OP: u32 = 30u;
const J_SLOTS: u32 = 40u;

const F_UNDER: u32 = 1u;
const F_OVER: u32 = 2u;
const F_SHADOW: u32 = 4u;
const F_GLOW: u32 = 8u;
const F_MASK: u32 = 16u;

fn jf(k: u32) -> f32 {
    return bitcast<f32>(job[k]);
}
fn ji(k: u32) -> i32 {
    return bitcast<i32>(job[k]);
}

fn load(slot: u32, i: u32) -> vec4<u32> {
    let b = slot * 8192u + i * 2u;
    let lo = atlas[b];
    let hi = atlas[b + 1u];
    return vec4<u32>(lo & 0xffffu, lo >> 16u, hi & 0xffffu, hi >> 16u);
}

fn store(slot: u32, i: u32, p: vec4<u32>) {
    let b = slot * 8192u + i * 2u;
    atlas[b] = p.x | (p.y << 16u);
    atlas[b + 1u] = p.z | (p.w << 16u);
}

fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.0031308 {
        return c * 12.92;
    }
    return 1.055 * pow(c, 1.0 / 2.4) - 0.055;
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        return c / 12.92;
    }
    return pow((c + 0.055) / 1.055, 2.4);
}

// as `unpremul_srgb`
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

// as `premul_fix15`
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

// how much a mask pixel lets through, as `mask_value`
fn mask_value(p: vec4<u32>) -> f32 {
    let u = unpremul_srgb(p);
    let lum = 0.2126 * u.x + 0.7152 * u.y + 0.0722 * u.z;
    return clamp(1.0 - u.w + u.w * lum, 0.0, 1.0);
}

fn floor_div(a: i32, b: i32) -> i32 {
    return i32(floor(f32(a) / f32(b)));
}

// the layer's pixel at canvas (x, y), its mask applied, as `masked_px` (clear past the window's
// tiles)
fn masked_at(x: i32, y: i32) -> vec4<u32> {
    let tx = floor_div(x, 64) - ji(J_WTX0);
    let ty = floor_div(y, 64) - ji(J_WTY0);
    let tw = i32(job[J_WTW]);
    let th = i32(job[J_WTH]);
    if tx < 0 || ty < 0 || tx >= tw || ty >= th {
        return vec4<u32>(0u);
    }
    let t = u32(ty * tw + tx);
    let slot = job[J_SLOTS + t];
    if slot == NONE {
        return vec4<u32>(0u);
    }
    let i = u32(y - floor_div(y, 64) * 64) * 64u + u32(x - floor_div(x, 64) * 64);
    let p = load(slot, i);
    if (job[J_FLAGS] & F_MASK) != 0u && p.w > 0u {
        let ms = job[J_SLOTS + u32(tw * th) + t];
        if ms != NONE {
            let v = mask_value(load(ms, i));
            return vec4<u32>(floor(vec4<f32>(p) * v + 0.5));
        }
    }
    return p;
}

fn plane(k: u32, i: u32) -> u32 {
    return k * job[J_WW] * job[J_WH] + i;
}

// the window's plane `k` at canvas (x, y) (0 past the window)
fn at(k: u32, x: i32, y: i32) -> f32 {
    let wx = x - ji(J_WX0);
    let wy = y - ji(J_WY0);
    if wx < 0 || wy < 0 || wx >= i32(job[J_WW]) || wy >= i32(job[J_WH]) {
        return 0.0;
    }
    return planes[plane(k, u32(wy) * job[J_WW] + u32(wx))];
}

@compute @workgroup_size(256, 1, 1)
fn pixels(@builtin(global_invocation_id) g: vec3<u32>) {
    let ww = job[J_WW];
    let wh = job[J_WH];
    let pass_no = pc.step;
    let flags = job[J_FLAGS];
    if pass_no == 7u {
        compose(g.x);
        return;
    }
    let i = g.x;
    if i >= ww * wh {
        return;
    }
    let x = ji(J_WX0) + i32(i % ww);
    let y = ji(J_WY0) + i32(i / ww);
    if pass_no == 0u {
        planes[plane(0u, i)] = f32(masked_at(x, y).w) / 32768.0;
        return;
    }
    let alpha = planes[plane(0u, i)];
    let shape = alpha >= 0.2;
    if pass_no == 1u {
        // squared distances' seeds: to the paint (under), to what's outside it (over)
        planes[plane(1u, i)] = select(FAR, 0.0, shape);
        planes[plane(2u, i)] = select(0.0, FAR, shape);
        return;
    }
    if pass_no == 4u {
        var under = 0.0;
        if (flags & F_UNDER) != 0u {
            under = clamp(jf(J_OUT_W) + 1.0 - sqrt(planes[plane(1u, i)]), 0.0, 1.0)
                * jf(J_STROKE_OP);
        }
        planes[plane(1u, i)] = under;
        if (flags & F_OVER) != 0u {
            planes[plane(2u, i)] = clamp(jf(J_IN_W) + 1.0 - sqrt(planes[plane(2u, i)]), 0.0, 1.0)
                * alpha * jf(J_STROKE_OP);
        } else {
            planes[plane(2u, i)] = 0.0;
        }
        // (shadow and glow follow the paint with its outline)
        var body = alpha;
        if (flags & F_UNDER) != 0u {
            body = max(alpha, under);
        }
        planes[plane(3u, i)] = body;
        planes[plane(4u, i)] = body;
    }
}

// ---- the distances (as the engine's `distance`), one line an invocation ----

const NEG_INF: u32 = 0xff800000u;
const POS_INF: u32 = 0x7f800000u;

// line `l` of plane `k` (its n values `stride` apart from `first`), in place; the line's
// room in `scratch` from `room`: f (n), v (n), z (n + 1), out (n)
fn distance_line(k: u32, first: u32, stride: u32, n: u32, room: u32) {
    let f = room;
    let v = room + n;
    let z = room + 2u * n;
    let o = room + 3u * n + 1u;
    for (var q = 0u; q < n; q++) {
        scratch[f + q] = bitcast<u32>(planes[plane(k, first + q * stride)]);
    }
    var kk = 0u;
    scratch[v] = 0u;
    scratch[z] = NEG_INF;
    scratch[z + 1u] = POS_INF;
    for (var q = 1u; q < n; q++) {
        let fq = bitcast<f32>(scratch[f + q]) + f32(q * q);
        var p = scratch[v + kk];
        var s = (fq - (bitcast<f32>(scratch[f + p]) + f32(p * p))) / f32(2u * (q - p));
        while s <= bitcast<f32>(scratch[z + kk]) {
            kk -= 1u;
            p = scratch[v + kk];
            s = (fq - (bitcast<f32>(scratch[f + p]) + f32(p * p))) / f32(2u * (q - p));
        }
        kk += 1u;
        scratch[v + kk] = q;
        scratch[z + kk] = bitcast<u32>(s);
        scratch[z + kk + 1u] = POS_INF;
    }
    kk = 0u;
    for (var q = 0u; q < n; q++) {
        while bitcast<f32>(scratch[z + kk + 1u]) < f32(q) {
            kk += 1u;
        }
        let p = scratch[v + kk];
        let dq = f32(q) - f32(p);
        scratch[o + q] = bitcast<u32>(dq * dq + bitcast<f32>(scratch[f + p]));
    }
    for (var q = 0u; q < n; q++) {
        planes[plane(k, first + q * stride)] = bitcast<f32>(scratch[o + q]);
    }
}

// ---- the box blurs (as the engine's `blur`, one pass of its three), one line an invocation ----

fn blur_line(k: u32, first: u32, stride: u32, n: u32, r: u32, room: u32) {
    let kf = 1.0 / f32(2u * r + 1u);
    var sum = 0.0;
    for (var q = 0u; q <= min(r, n - 1u); q++) {
        sum += planes[plane(k, first + q * stride)];
    }
    for (var q = 0u; q < n; q++) {
        scratch[room + q] = bitcast<u32>(sum * kf);
        if q + r + 1u < n {
            sum += planes[plane(k, first + (q + r + 1u) * stride)];
        }
        if q >= r {
            sum -= planes[plane(k, first + (q - r) * stride)];
        }
    }
    for (var q = 0u; q < n; q++) {
        planes[plane(k, first + q * stride)] = bitcast<f32>(scratch[room + q]);
    }
}

@compute @workgroup_size(64, 1, 1)
fn lines(@builtin(global_invocation_id) g: vec3<u32>) {
    let ww = job[J_WW];
    let wh = job[J_WH];
    let pass_no = pc.step;
    let flags = job[J_FLAGS];
    let line = g.x;
    let room_n = max(ww, wh);
    let room = line * (4u * room_n + 1u);
    if pass_no == 2u || pass_no == 3u {
        // the distances: both planes (under: plane 1, over: plane 2), this line of each
        let rows = pass_no == 2u;
        let count = select(ww, wh, rows);
        if line >= count {
            return;
        }
        let n = select(wh, ww, rows);
        let first = select(line, line * ww, rows);
        let stride = select(ww, 1u, rows);
        if (flags & F_UNDER) != 0u {
            distance_line(1u, first, stride, n, room);
        }
        if (flags & F_OVER) != 0u {
            distance_line(2u, first, stride, n, room);
        }
        return;
    }
    if pass_no == 5u || pass_no == 6u {
        let k = pc.plane;
        let r = select(job[J_GLOW_R], job[J_SHADOW_R], k == 3u);
        let rows = pass_no == 5u;
        let count = select(ww, wh, rows);
        if line >= count {
            return;
        }
        let n = select(wh, ww, rows);
        let first = select(line, line * ww, rows);
        let stride = select(ww, 1u, rows);
        blur_line(k, first, stride, n, r, room);
    }
}

// ---- each pixel of the tiles made, as `render_band` lays it ----

fn lay(acc: vec4<f32>, cs: vec3<f32>, as_: f32) -> vec4<f32> {
    if as_ <= 0.0 {
        return acc;
    }
    let ao = as_ + acc.w * (1.0 - as_);
    let c = (cs * as_ + acc.xyz * acc.w * (1.0 - as_)) / ao;
    return vec4<f32>(c, ao);
}

fn compose(gi: u32) {
    let otw = job[J_OTW];
    let oth = job[J_OTH];
    let t = gi / 4096u;
    if t >= otw * oth {
        return;
    }
    let i = gi % 4096u;
    let tx = ji(J_OTX0) + i32(t % otw);
    let ty = ji(J_OTY0) + i32(t / otw);
    let x = tx * 64 + i32(i % 64u);
    let y = ty * 64 + i32(i / 64u);
    let tw = job[J_WTW];
    let th = job[J_WTH];
    let slot = job[J_SLOTS + 2u * tw * th + t];
    if slot == NONE {
        return;
    }
    let flags = job[J_FLAGS];
    let p = masked_at(x, y);
    let ao = at(2u, x, y);
    if p.w >= ONE && ao <= 0.0 {
        store(slot, i, p);
        return;
    }
    var a_shadow = 0.0;
    if (flags & F_SHADOW) != 0u {
        a_shadow = at(3u, x - ji(J_SHADOW_X), y - ji(J_SHADOW_Y)) * jf(J_SHADOW_OP);
    }
    var a_glow = 0.0;
    if (flags & F_GLOW) != 0u {
        a_glow = min(at(4u, x, y) * 2.0, 1.0) * jf(J_GLOW_OP);
    }
    let a_under = at(1u, x, y);
    if a_shadow <= 0.0 && a_glow <= 0.0 && a_under <= 0.0 && ao <= 0.0 {
        store(slot, i, p);
        return;
    }
    let sc = vec3<f32>(jf(J_STROKE_C), jf(J_STROKE_C + 1u), jf(J_STROKE_C + 2u));
    var acc = vec4<f32>(0.0);
    acc = lay(acc, vec3<f32>(jf(J_SHADOW_C), jf(J_SHADOW_C + 1u), jf(J_SHADOW_C + 2u)), a_shadow);
    acc = lay(acc, vec3<f32>(jf(J_GLOW_C), jf(J_GLOW_C + 1u), jf(J_GLOW_C + 2u)), a_glow);
    acc = lay(acc, sc, a_under);
    let u = unpremul_srgb(p);
    acc = lay(acc, u.xyz, u.w);
    acc = lay(acc, sc, ao);
    store(slot, i, premul_fix15(acc.xyz, acc.w));
}
