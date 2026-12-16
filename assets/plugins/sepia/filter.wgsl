// Sepia tone: Krayumi's sample filter plugin.
//
// `shade` is called once for every pixel of the layer:
//   colour  the pixel, straight (not premultiplied) sRGB, 0–1, with its alpha
//   at      where it is, in pixels from the top left
//   p       the settings from plugin.json, in order: p.x = Strength, p.y = Dark edge
// It returns the new colour (Krayumi clamps it to 0–1).
// `px(x, y)` reads any other pixel of the layer, and `size()` is the layer's size.
// A filter can't loop: write out what it needs, as the edge darkening below does.

fn sepia(c: vec3<f32>) -> vec3<f32> {
    let r = dot(c, vec3<f32>(0.393, 0.769, 0.189));
    let g = dot(c, vec3<f32>(0.349, 0.686, 0.168));
    let b = dot(c, vec3<f32>(0.272, 0.534, 0.131));
    return min(vec3<f32>(r, g, b), vec3<f32>(1.0));
}

fn shade(colour: vec4<f32>, at: vec2<i32>, p: vec4<f32>) -> vec4<f32> {
    let toned = mix(colour.rgb, sepia(colour.rgb), p.x);
    // the dark edge: 0 in the middle, 1 in the corners
    let s = vec2<f32>(size());
    let d = (vec2<f32>(at) + vec2<f32>(0.5)) / s - vec2<f32>(0.5);
    let edge = smoothstep(0.25, 0.75, length(d) * 1.41421);
    return vec4<f32>(toned * (1.0 - edge * p.y), colour.a);
}
