//! The interface's renderer: a list of quads (rounded rectangles, glyphs, pictures) drawn
//! into a frame with one shader (`shaders/quads.wgsl`), glyphs and pictures from an atlas.

use std::ffi::c_void;

use ash::vk;

use super::{COLOR_RANGE, Canvas, Compositor, Ctx, Error, FrameImage, Gpu, Result};

/// The atlas is this many pixels a side (RGBA8, premultiplied).
pub const ATLAS_SIZE: u32 = 2048;
/// Kind 7's params.z for a light map (Quad::canvas_light) rather than a video's tint.
const LIGHT_MAP: f32 = -2.0;
/// The shader's kind for a frosted panel (#1151).
const FROSTED: f32 = 10.0;
/// The shader's kind for the canvas.
const CANVAS: f32 = 4.0;

/// Frosted panels (#1151) see the canvas through its map: each takes the map of the canvas
/// drawn before it (kind 4, the canvas itself, not a second picture over it). One with no
/// canvas under it is its tint, made solid.
pub fn frost_from_canvas(quads: &mut [Quad]) {
    let mut canvas: Option<([f32; 4], [f32; 4])> = None;
    for q in quads.iter_mut() {
        if q.params[3] == CANVAS && q.params[2] < 1.0 {
            canvas = Some((q.uv, q.border_color));
        } else if q.params[3] == FROSTED {
            match canvas {
                Some((uv, map_t)) => {
                    q.uv = uv;
                    q.border_color = map_t;
                }
                None => {
                    // (a plain rounded rectangle, the tint at full strength: as faded as
                    // the panel is)
                    let k = q.params[2].clamp(0.0, 1.0);
                    let a = q.fill[3].max(0.0001);
                    q.fill = [q.fill[0] / a * k, q.fill[1] / a * k, q.fill[2] / a * k, k];
                    q.params[1] = 0.0;
                    q.params[2] = 0.0;
                    q.params[3] = 0.0;
                }
            }
        }
    }
}

const SPIRV: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/quads.spv"));

/// One thing to draw. Colours are straight (not premultiplied) RGBA, 0–1; the builders
/// premultiply.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quad {
    rect: [f32; 4],
    fill: [f32; 4],
    border_color: [f32; 4],
    uv: [f32; 4],
    params: [f32; 4],
    clip: [f32; 4],
}

fn premul(c: [f32; 4]) -> [f32; 4] {
    [c[0] * c[3], c[1] * c[3], c[2] * c[3], c[3]]
}

const NO_CLIP: [f32; 4] = [-1e9, -1e9, 1e9, 1e9];

impl Quad {
    /// The same, `k` as opaque (0 → 1): its colours scaled (they're premultiplied), for a
    /// part of the interface fading in or out.
    pub fn faded(mut self, k: f32) -> Quad {
        let k = k.clamp(0.0, 1.0);
        for c in self.fill.iter_mut().chain(self.border_color.iter_mut()) {
            *c *= k;
        }
        // (a frosted panel: the drawing behind fades with it, #1151)
        if self.is_frosted() {
            self.params[2] *= k;
        }
        self
    }

    /// The canvas (the picture given to [`Renderer2d::draw_layered`]), shown over the
    /// rectangle (x, y, w, h, frame pixels) through `map`: frame pixel → canvas pixel as
    /// `[a, b, c, d, tx, ty]` (`canvas = (a·x + b·y + tx, c·x + d·y + ty)`). Outside the
    /// canvas, `outside` shows. `size` is the canvas's size; `sharp` shows its pixels as
    /// squares (zoomed in) rather than smoothed.
    pub fn canvas(
        rect: [f32; 4],
        map: [f32; 6],
        size: [f32; 2],
        outside: [f32; 4],
        sharp: bool,
    ) -> Quad {
        Quad {
            rect,
            fill: premul(outside),
            border_color: [map[4], map[5], size[0], size[1]],
            uv: [map[0], map[1], map[2], map[3]],
            params: [0.0, if sharp { 1.0 } else { 0.0 }, 0.0, 4.0],
            clip: NO_CLIP,
        }
    }

    /// The canvas as [`Quad::canvas`] (over `rect` through `map`) with a reference video
    /// multiplied into it, as on a light table: the video (a picture in the atlas at
    /// `atlas_uv`) fitted inside the canvas, centred, at `opacity`; `tint` its darks' colour
    /// (None: the video's own colours). Only the video's part of the canvas is drawn, over
    /// the canvas quad. It turns and flips with the view, as the canvas does.
    pub fn canvas_video(
        rect: [f32; 4],
        map: [f32; 6],
        size: [f32; 2],
        sharp: bool,
        atlas_uv: [f32; 4],
        opacity: f32,
        tint: Option<[u8; 3]>,
    ) -> Quad {
        let z = match tint {
            Some([r, g, b]) => ((r as u32) << 16 | (g as u32) << 8 | b as u32) as f32,
            None => -1.0,
        };
        Quad {
            rect,
            fill: atlas_uv,
            border_color: [map[4], map[5], size[0], size[1]],
            uv: [map[0], map[1], map[2], map[3]],
            params: [opacity, if sharp { 1.0 } else { 0.0 }, z, 7.0],
            clip: NO_CLIP,
        }
    }

    /// The canvas with a light map multiplied into it (Guides › Light sources), as
    /// [`Quad::canvas_video`]: the map (a picture in the atlas, the canvas's shape, fitted
    /// over it) is how much light falls on each place, halved (mid grey: as it is), and its
    /// alpha where it applies; `opacity` how strongly it shows.
    pub fn canvas_light(
        rect: [f32; 4],
        map: [f32; 6],
        size: [f32; 2],
        sharp: bool,
        atlas_uv: [f32; 4],
        opacity: f32,
    ) -> Quad {
        Quad {
            rect,
            fill: atlas_uv,
            border_color: [map[4], map[5], size[0], size[1]],
            uv: [map[0], map[1], map[2], map[3]],
            params: [opacity, if sharp { 1.0 } else { 0.0 }, LIGHT_MAP, 7.0],
            clip: NO_CLIP,
        }
    }

    /// The canvas as [`Quad::canvas`] (over `rect` through `map`) on a paper look, only on
    /// screen (S17-T20): the page's colour and grain multiplied into it, as paint on that
    /// paper (see-through parts show the paper). `paper` 1 cold-press, 2 toned grey, 3 kraft,
    /// 4 manga paper with a light grid. Only the canvas's part is drawn, over the canvas
    /// quad; [`Quad::look`] and [`Quad::vision`] apply to it as to that.
    pub fn canvas_paper(
        rect: [f32; 4],
        map: [f32; 6],
        size: [f32; 2],
        paper: u8,
        sharp: bool,
    ) -> Quad {
        Quad {
            rect,
            fill: [0.0; 4],
            border_color: [map[4], map[5], size[0], size[1]],
            uv: [map[0], map[1], map[2], map[3]],
            params: [f32::from(paper), if sharp { 1.0 } else { 0.0 }, 0.0, 8.0],
            clip: NO_CLIP,
        }
    }

    /// A rectangle filled with a pattern, behind the page (S17-T20): `pattern` 1 a wooden
    /// desk, 2 a cutting mat, 3 slate; `a` and `b` its two colours (straight RGBA). Takes
    /// `radius`; the pattern stays with the rectangle.
    pub fn pattern(x: f32, y: f32, w: f32, h: f32, pattern: u8, a: [f32; 4], b: [f32; 4]) -> Quad {
        Quad {
            rect: [x, y, w, h],
            fill: premul(a),
            border_color: premul(b),
            uv: [f32::from(pattern), 0.0, 0.0, 0.0],
            params: [0.0, 0.0, 0.0, 9.0],
            clip: NO_CLIP,
        }
    }

    /// A piece of the second picture (the pixels being moved) shown through a projective
    /// map: over `rect` (frame pixels, the piece's bounds on screen), frame pixel → its
    /// pixel as `h` (row-major 3×3: `(h0·x + h1·y + h2, h3·x + h4·y + h5) / (h6·x + h7·y +
    /// h8)`), only its pixels inside `src` (x0, y0, x1, y1) shown. `size` is the picture's
    /// size. Distort is one piece, a warp many.
    pub fn second_projective(
        rect: [f32; 4],
        h: [f32; 9],
        src: [f32; 4],
        size: [f32; 2],
        sharp: bool,
    ) -> Quad {
        Quad {
            rect,
            fill: src,
            border_color: [h[2], h[5], size[0], size[1]],
            uv: [h[0], h[1], h[3], h[4]],
            params: [0.0, if sharp { 1.0 } else { 0.0 }, 1.0, 5.0],
            clip: [h[6], h[7], h[8], 0.0],
        }
    }

    /// A canvas quad (of the canvas or the second picture, as [`Quad::second`] or
    /// [`Quad::second_projective`]) as it looks for checking light and dark, only on
    /// screen: `look` 1 grey, 2 or 3 notan's flat tones (0: as it is); `squint` blurred.
    pub fn look(mut self, look: u8, squint: bool) -> Quad {
        // (sharp, the colour-blindness preview and colour cycling kept)
        let keep = (self.params[1] as u32) & (1 | 7 << 4 | 128);
        let flags = keep | (u32::from(look.min(3)) << 1) | (u32::from(squint) << 3);
        self.params[1] = flags as f32;
        self
    }

    /// A canvas quad (as [`Quad::look`]) as colour-blind eyes see it, only on screen:
    /// `vision` 1–6 ([`colour::vision::Vision::index`]: protanopia, deuteranopia,
    /// tritanopia, then their "-anomaly" forms); 0 as it is. Shown before `look`'s grey.
    pub fn vision(mut self, vision: u8) -> Quad {
        let flags = (self.params[1] as u32) & !(7 << 4) | (u32::from(vision.min(6)) << 4);
        self.params[1] = flags as f32;
        self
    }

    /// A canvas quad (as [`Quad::look`]) with pixel art's colour cycling shown (the
    /// colours [`set_cycle`] gives).
    pub fn cycling(mut self, on: bool) -> Quad {
        let f = self.params[1] as u32 & !128 | if on { 128 } else { 0 };
        self.params[1] = f as f32;
        self
    }

    /// A canvas quad showing the second picture (see [`Renderer2d::draw_canvases`]).
    pub fn second(mut self) -> Quad {
        self.params[2] = 1.0;
        self
    }

    /// A canvas quad showing the second picture at `opacity` (0–1), over what's under it.
    pub fn second_faded(mut self, opacity: f32) -> Quad {
        self.params[2] = 2.0 + opacity.clamp(0.0, 1.0);
        self
    }

    /// Its rectangle (x, y, w, h), for checks.
    pub fn rect_xywh(&self) -> [f32; 4] {
        self.rect
    }

    /// What of it can show (its rectangle within its clip, x0 y0 x1 y1), None when nothing
    /// (clipped away, or a shadow), for checks.
    pub fn shown_bounds(&self) -> Option<[f32; 4]> {
        if self.params[2] > 0.0 || (self.fill[3] <= 0.001 && self.border_color[3] <= 0.001) {
            return None;
        }
        let r = self.rect;
        let c = self.clip;
        let b = [
            r[0].max(c[0]),
            r[1].max(c[1]),
            (r[0] + r[2]).min(c[2]),
            (r[1] + r[3]).min(c[3]),
        ];
        (b[2] - b[0] > 0.5 && b[3] - b[1] > 0.5).then_some(b)
    }

    /// Its fill colour (premultiplied), for checks.
    pub fn fill_rgba(&self) -> [f32; 4] {
        self.fill
    }

    /// A filled rectangle (pixels).
    pub fn rect(x: f32, y: f32, w: f32, h: f32, fill: [f32; 4]) -> Quad {
        Quad {
            rect: [x, y, w, h],
            fill: premul(fill),
            border_color: [0.0; 4],
            uv: [0.0; 4],
            params: [0.0; 4],
            clip: NO_CLIP,
        }
    }
    /// A frosted panel (#1151): the drawing behind it shows through blurred (about `blur`
    /// screen pixels) under `tint` (its alpha how much of the tint covers it), with rounded
    /// corners as [`Quad::radius`] gives. The renderer finds the canvas behind it
    /// ([`frost_from_canvas`]); with no canvas drawn it's the tint, solid.
    pub fn frosted(x: f32, y: f32, w: f32, h: f32, tint: [f32; 4], blur: f32) -> Quad {
        Quad {
            rect: [x, y, w, h],
            fill: premul(tint),
            border_color: [0.0; 4],
            uv: [0.0; 4],
            // (params.z: how much of it shows, faded in and out with its card)
            params: [0.0, blur.max(0.0), 1.0, FROSTED],
            clip: NO_CLIP,
        }
    }

    /// Whether it's a frosted panel ([`Quad::frosted`]).
    pub fn is_frosted(&self) -> bool {
        self.params[3] == FROSTED
    }

    /// Whether it's a plain rectangle filled solid (no shadow, picture or glass), for checks.
    pub fn is_solid(&self) -> bool {
        self.params[3] == 0.0 && self.params[2] <= 0.0 && self.fill[3] > 0.9
    }

    /// Rounded corners.
    pub fn radius(mut self, r: f32) -> Quad {
        self.params[0] = r;
        self
    }
    /// A border inside the edge.
    pub fn border(mut self, width: f32, color: [f32; 4]) -> Quad {
        self.params[1] = width;
        self.border_color = premul(color);
        self
    }
    /// Make it a soft shadow (its fill the shadow's colour) fading over `blur` pixels.
    pub fn shadow(mut self, blur: f32) -> Quad {
        self.params[2] = blur.max(0.01);
        self
    }
    /// A glyph: the atlas's alpha at `uv` (u0, v0, u1, v1 in 0–1), in `color`.
    pub fn glyph(x: f32, y: f32, w: f32, h: f32, uv: [f32; 4], color: [f32; 4]) -> Quad {
        Quad {
            rect: [x, y, w, h],
            fill: premul(color),
            border_color: [0.0; 4],
            uv,
            params: [0.0, 0.0, 0.0, 1.0],
            clip: NO_CLIP,
        }
    }
    /// A picture from the atlas (premultiplied there), at `opacity`.
    pub fn image(x: f32, y: f32, w: f32, h: f32, uv: [f32; 4], opacity: f32) -> Quad {
        Quad {
            rect: [x, y, w, h],
            fill: [opacity; 4],
            border_color: [0.0; 4],
            uv,
            params: [0.0, 0.0, 0.0, 2.0],
            clip: NO_CLIP,
        }
    }
    /// Scaled by `s` (logical to device pixels): position, size, corners, border, shadow
    /// and clip.
    pub fn scaled(mut self, s: f32) -> Quad {
        for v in &mut self.rect {
            *v *= s;
        }
        if self.params[3] == 5.0 {
            // a projective piece: (h0·X + h1·Y + s·h2, h3·X + h4·Y + s·h5) / (h6·X + h7·Y +
            // s·h8) takes the scaled pixels X = s·x the same (its flags and `src` stay)
            self.border_color[0] *= s;
            self.border_color[1] *= s;
            self.clip[2] *= s;
            return self;
        }
        if self.params[3] == 4.0 || self.params[3] == 7.0 || self.params[3] == 8.0 {
            // a canvas: its map now takes the scaled pixels; its corners scale (a video's
            // params.x is its opacity, a paper's its look)
            for v in &mut self.uv {
                *v /= s;
            }
            if self.params[3] == 4.0 {
                self.params[0] *= s;
            }
            if self.clip != NO_CLIP {
                for v in &mut self.clip {
                    *v *= s;
                }
            }
            return self;
        }
        if self.params[3] == 6.0 {
            // a line: its ends are pixels too
            for v in &mut self.uv {
                *v *= s;
            }
        }
        self.params[0] *= s;
        self.params[1] *= s;
        // (a frosted panel's params.z is how much of it shows, not a length, #1167)
        if !self.is_frosted() {
            self.params[2] *= s;
        }
        if self.clip != NO_CLIP {
            for v in &mut self.clip {
                *v *= s;
            }
        }
        self
    }
    /// Moved by (dx, dy), its clip too.
    pub fn moved(mut self, dx: f32, dy: f32) -> Quad {
        self.rect[0] += dx;
        self.rect[1] += dy;
        if self.params[3] == 5.0 {
            // a projective piece: the same pixel shows (dx, dy) further on (its map's last
            // column takes the move; it has no clip)
            let [h0, h1, h3, h4] = self.uv;
            self.border_color[0] -= h0 * dx + h1 * dy;
            self.border_color[1] -= h3 * dx + h4 * dy;
            self.clip[2] -= self.clip[0] * dx + self.clip[1] * dy;
            return self;
        }
        if self.params[3] == 4.0 || self.params[3] == 7.0 || self.params[3] == 8.0 {
            // a canvas: the same canvas pixel shows (dx, dy) further on
            let [a, b, c, d] = self.uv;
            self.border_color[0] -= a * dx + b * dy;
            self.border_color[1] -= c * dx + d * dy;
        }
        if self.params[3] == 6.0 {
            // a line: its ends move
            self.uv = [
                self.uv[0] + dx,
                self.uv[1] + dy,
                self.uv[2] + dx,
                self.uv[3] + dy,
            ];
        }
        if self.clip != NO_CLIP {
            self.clip = [
                self.clip[0] + dx,
                self.clip[1] + dy,
                self.clip[2] + dx,
                self.clip[3] + dy,
            ];
        }
        self
    }
    /// A rectangle filled with a gradient from `from` to `to` (straight RGBA), along
    /// (dx, dy): (1, 0) runs left to right, (0, 1) top to bottom. Takes `radius`, not a
    /// border or shadow.
    pub fn gradient(
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        from: [f32; 4],
        to: [f32; 4],
        dir: (f32, f32),
    ) -> Quad {
        let len = (dir.0 * dir.0 + dir.1 * dir.1).sqrt().max(1e-6);
        Quad {
            rect: [x, y, w, h],
            fill: premul(from),
            border_color: premul(to),
            uv: [dir.0 / len, dir.1 / len, 0.0, 0.0],
            params: [0.0, 0.0, 0.0, 3.0],
            clip: NO_CLIP,
        }
    }

    /// Only inside this rectangle (x0, y0, x1, y1).
    /// A line from `a` to `b` (frame pixels), `width` wide, its edges smoothed: one quad
    /// for a line at any angle.
    pub fn segment(a: (f32, f32), b: (f32, f32), width: f32, color: [f32; 4]) -> Quad {
        let pad = width / 2.0 + 1.0;
        let (x0, y0) = (a.0.min(b.0) - pad, a.1.min(b.1) - pad);
        let (x1, y1) = (a.0.max(b.0) + pad, a.1.max(b.1) + pad);
        Quad {
            rect: [x0, y0, x1 - x0, y1 - y0],
            fill: premul(color),
            border_color: [0.0; 4],
            uv: [a.0, a.1, b.0, b.1],
            params: [width, 0.0, 0.0, 6.0],
            clip: NO_CLIP,
        }
    }

    pub fn clip(mut self, c: [f32; 4]) -> Quad {
        // (a projective piece keeps its map's last row there: it isn't clipped)
        if self.params[3] == 5.0 {
            return self;
        }
        // (within any clip it has already: a scroll area inside another keeps its own)
        let o = self.clip;
        self.clip = [
            o[0].max(c[0]),
            o[1].max(c[1]),
            o[2].min(c[2]),
            o[3].min(c[3]),
        ];
        self
    }
}

/// Draws quad lists into frames.
pub struct Renderer2d {
    device: ash::Device,
    /// frames' ends handed to the compositor (Linux; off once the kernel can't take one)
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    hand_on: bool,
    /// the frame the GPU may still be drawing (the atlas's staging is written after it)
    sync: std::sync::Arc<super::FrameSync>,
    set_layout: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    pool: vk::DescriptorPool,
    set: vk::DescriptorSet,
    sampler: vk::Sampler,
    atlas: vk::Image,
    atlas_memory: vk::DeviceMemory,
    atlas_view: vk::ImageView,
    /// what bindings 2 and 3 show: a picture's serial (0: the atlas; u64::MAX: nothing yet)
    bound_canvas: [u64; 2],
    staging: vk::Buffer,
    staging_memory: vk::DeviceMemory,
    staging_ptr: *mut u8,
    pending: Vec<[u32; 4]>,
    atlas_ready: bool,
    instances: vk::Buffer,
    instances_memory: vk::DeviceMemory,
    instances_ptr: *mut Quad,
    capacity: usize,
}

impl Renderer2d {
    pub fn new(gpu: &Gpu) -> Result<Renderer2d> {
        let d = &gpu.device;
        unsafe {
            let words = ash::util::read_spv(&mut std::io::Cursor::new(SPIRV))
                .map_err(|_| Error::Missing("the shader"))?;
            let module = d
                .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)
                .ctx("vkCreateShaderModule")?;
            let bindings = [
                vk::DescriptorSetLayoutBinding::default()
                    .binding(0)
                    .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::FRAGMENT),
                vk::DescriptorSetLayoutBinding::default()
                    .binding(1)
                    .descriptor_type(vk::DescriptorType::SAMPLER)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::FRAGMENT),
                // the canvas and a second picture (the atlas stands in when there's none)
                vk::DescriptorSetLayoutBinding::default()
                    .binding(2)
                    .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::FRAGMENT),
                vk::DescriptorSetLayoutBinding::default()
                    .binding(3)
                    .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::FRAGMENT),
            ];
            let set_layout = d
                .create_descriptor_set_layout(
                    &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                    None,
                )
                .ctx("vkCreateDescriptorSetLayout")?;
            let push = [vk::PushConstantRange::default()
                .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
                .offset(0)
                .size(128)];
            let set_layouts = [set_layout];
            let layout = d
                .create_pipeline_layout(
                    &vk::PipelineLayoutCreateInfo::default()
                        .set_layouts(&set_layouts)
                        .push_constant_ranges(&push),
                    None,
                )
                .ctx("vkCreatePipelineLayout")?;

            let stages = [
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::VERTEX)
                    .module(module)
                    .name(c"vs"),
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::FRAGMENT)
                    .module(module)
                    .name(c"fs"),
            ];
            let binding = [vk::VertexInputBindingDescription::default()
                .binding(0)
                .stride(std::mem::size_of::<Quad>() as u32)
                .input_rate(vk::VertexInputRate::INSTANCE)];
            let attrs: Vec<_> = (0..6)
                .map(|i| {
                    vk::VertexInputAttributeDescription::default()
                        .location(i)
                        .binding(0)
                        .format(vk::Format::R32G32B32A32_SFLOAT)
                        .offset(i * 16)
                })
                .collect();
            let vertex = vk::PipelineVertexInputStateCreateInfo::default()
                .vertex_binding_descriptions(&binding)
                .vertex_attribute_descriptions(&attrs);
            let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
                .topology(vk::PrimitiveTopology::TRIANGLE_STRIP);
            let viewport = vk::PipelineViewportStateCreateInfo::default()
                .viewport_count(1)
                .scissor_count(1);
            let raster = vk::PipelineRasterizationStateCreateInfo::default()
                .polygon_mode(vk::PolygonMode::FILL)
                .cull_mode(vk::CullModeFlags::NONE)
                .line_width(1.0);
            let multisample = vk::PipelineMultisampleStateCreateInfo::default()
                .rasterization_samples(vk::SampleCountFlags::TYPE_1);
            let blend = [vk::PipelineColorBlendAttachmentState::default()
                .blend_enable(true)
                .src_color_blend_factor(vk::BlendFactor::ONE)
                .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                .color_blend_op(vk::BlendOp::ADD)
                .src_alpha_blend_factor(vk::BlendFactor::ONE)
                .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                .alpha_blend_op(vk::BlendOp::ADD)
                .color_write_mask(vk::ColorComponentFlags::RGBA)];
            let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend);
            let dynamic = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
            let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic);
            let formats = [vk::Format::B8G8R8A8_UNORM];
            let mut rendering =
                vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&formats);
            let info = vk::GraphicsPipelineCreateInfo::default()
                .stages(&stages)
                .vertex_input_state(&vertex)
                .input_assembly_state(&assembly)
                .viewport_state(&viewport)
                .rasterization_state(&raster)
                .multisample_state(&multisample)
                .color_blend_state(&blend)
                .dynamic_state(&dynamic)
                .layout(layout)
                .push_next(&mut rendering);
            let pipeline = d
                .create_graphics_pipelines(gpu.pipeline_cache, &[info], None)
                .map_err(|(_, e)| Error::Vk("vkCreateGraphicsPipelines", e))?[0];
            d.destroy_shader_module(module, None);

            // the atlas
            let atlas = d
                .create_image(
                    &vk::ImageCreateInfo::default()
                        .image_type(vk::ImageType::TYPE_2D)
                        .format(vk::Format::R8G8B8A8_UNORM)
                        .extent(vk::Extent3D {
                            width: ATLAS_SIZE,
                            height: ATLAS_SIZE,
                            depth: 1,
                        })
                        .mip_levels(1)
                        .array_layers(1)
                        .samples(vk::SampleCountFlags::TYPE_1)
                        .tiling(vk::ImageTiling::OPTIMAL)
                        .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST)
                        .initial_layout(vk::ImageLayout::UNDEFINED),
                    None,
                )
                .ctx("vkCreateImage")?;
            let req = d.get_image_memory_requirements(atlas);
            let ty = gpu
                .memory_type(req.memory_type_bits, vk::MemoryPropertyFlags::DEVICE_LOCAL)
                .ok_or(Error::Missing("GPU memory for the atlas"))?;
            let atlas_memory = d
                .allocate_memory(
                    &vk::MemoryAllocateInfo::default()
                        .allocation_size(req.size)
                        .memory_type_index(ty),
                    None,
                )
                .ctx("vkAllocateMemory")?;
            d.bind_image_memory(atlas, atlas_memory, 0)
                .ctx("vkBindImageMemory")?;
            let atlas_view = d
                .create_image_view(
                    &vk::ImageViewCreateInfo::default()
                        .image(atlas)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(vk::Format::R8G8B8A8_UNORM)
                        .subresource_range(COLOR_RANGE),
                    None,
                )
                .ctx("vkCreateImageView")?;
            let sampler = d
                .create_sampler(
                    &vk::SamplerCreateInfo::default()
                        .mag_filter(vk::Filter::LINEAR)
                        .min_filter(vk::Filter::LINEAR)
                        .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                        .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                        .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE),
                    None,
                )
                .ctx("vkCreateSampler")?;
            let sizes = [
                vk::DescriptorPoolSize {
                    ty: vk::DescriptorType::SAMPLED_IMAGE,
                    descriptor_count: 3,
                },
                vk::DescriptorPoolSize {
                    ty: vk::DescriptorType::SAMPLER,
                    descriptor_count: 1,
                },
            ];
            let pool = d
                .create_descriptor_pool(
                    &vk::DescriptorPoolCreateInfo::default()
                        .max_sets(1)
                        .pool_sizes(&sizes),
                    None,
                )
                .ctx("vkCreateDescriptorPool")?;
            let set = d
                .allocate_descriptor_sets(
                    &vk::DescriptorSetAllocateInfo::default()
                        .descriptor_pool(pool)
                        .set_layouts(&set_layouts),
                )
                .ctx("vkAllocateDescriptorSets")?[0];
            let img = [vk::DescriptorImageInfo::default()
                .image_view(atlas_view)
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
            let smp = [vk::DescriptorImageInfo::default().sampler(sampler)];
            d.update_descriptor_sets(
                &[
                    vk::WriteDescriptorSet::default()
                        .dst_set(set)
                        .dst_binding(0)
                        .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                        .image_info(&img),
                    vk::WriteDescriptorSet::default()
                        .dst_set(set)
                        .dst_binding(1)
                        .descriptor_type(vk::DescriptorType::SAMPLER)
                        .image_info(&smp),
                    vk::WriteDescriptorSet::default()
                        .dst_set(set)
                        .dst_binding(2)
                        .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                        .image_info(&img),
                    vk::WriteDescriptorSet::default()
                        .dst_set(set)
                        .dst_binding(3)
                        .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                        .image_info(&img),
                ],
                &[],
            );
            let size = (ATLAS_SIZE * ATLAS_SIZE * 4) as u64;
            let (staging, staging_memory, staging_ptr) =
                host_buffer(gpu, size, vk::BufferUsageFlags::TRANSFER_SRC)?;
            let (instances, instances_memory, instances_ptr) = host_buffer(
                gpu,
                1024 * std::mem::size_of::<Quad>() as u64,
                vk::BufferUsageFlags::VERTEX_BUFFER,
            )?;
            Ok(Renderer2d {
                hand_on: true,
                sync: gpu.sync.clone(),
                device: d.clone(),
                set_layout,
                layout,
                pipeline,
                pool,
                set,
                sampler,
                atlas,
                atlas_memory,
                atlas_view,
                bound_canvas: [0; 2],
                staging,
                staging_memory,
                staging_ptr: staging_ptr as *mut u8,
                pending: Vec::new(),
                atlas_ready: false,
                instances,
                instances_memory,
                instances_ptr: instances_ptr as *mut Quad,
                capacity: 1024,
            })
        }
    }

    /// Put pixels (premultiplied RGBA8, rows packed) into the atlas at (x, y); they go up
    /// with the next draw.
    pub fn atlas_put_now(&mut self, x: u32, y: u32, w: u32, h: u32, rgba: &[u8]) {
        assert!(x + w <= ATLAS_SIZE && y + h <= ATLAS_SIZE && rgba.len() == (w * h * 4) as usize);
        // (the last frame may still be copying from the staging buffer)
        let _ = self.sync.settle();
        for row in 0..h {
            let dst = ((y + row) * ATLAS_SIZE + x) as usize * 4;
            let src = (row * w) as usize * 4;
            // SAFETY: inside the mapped staging buffer, which mirrors the atlas
            unsafe {
                std::ptr::copy_nonoverlapping(
                    rgba[src..].as_ptr(),
                    self.staging_ptr.add(dst),
                    w as usize * 4,
                );
            }
        }
        self.pending.push([x, y, w, h]);
    }

    /// Draw `quads`, in order, into `frame` over `clear`, and hand it to the compositor.
    pub fn draw(
        &mut self,
        gpu: &Gpu,
        frame: &FrameImage,
        clear: [f32; 4],
        quads: &[Quad],
    ) -> Result<()> {
        self.draw_layered(gpu, frame, clear, quads, None)
    }

    /// Draw `quads`, in order, into `frame` over `clear`, with `canvas` (its changes go up
    /// first) available to [`Quad::canvas`] quads, and hand it to the compositor.
    pub fn draw_layered(
        &mut self,
        gpu: &Gpu,
        frame: &FrameImage,
        clear: [f32; 4],
        quads: &[Quad],
        canvas: Option<&mut Canvas>,
    ) -> Result<()> {
        self.draw_canvases(gpu, frame, clear, quads, canvas, None)
    }

    /// [`Renderer2d::draw_layered`] with a second picture, `second`, for
    /// [`Quad::canvas`] quads marked [`Quad::second`] (e.g. pixels being moved).
    pub fn draw_canvases(
        &mut self,
        gpu: &Gpu,
        frame: &FrameImage,
        clear: [f32; 4],
        quads: &[Quad],
        canvas: Option<&mut Canvas>,
        second: Option<&mut Canvas>,
    ) -> Result<()> {
        self.draw_composited(gpu, frame, clear, quads, canvas, second, None)
    }

    /// [`Renderer2d::draw_canvases`], with the layers composited on the GPU first: what
    /// `layers` composites goes into `canvas` (after the canvas's own uploads, if any).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_composited(
        &mut self,
        gpu: &Gpu,
        frame: &FrameImage,
        clear: [f32; 4],
        quads: &[Quad],
        canvas: Option<&mut Canvas>,
        second: Option<&mut Canvas>,
        mut layers: Option<&mut Compositor>,
    ) -> Result<()> {
        // (the last frame may still read what's written here: waited for only if it isn't
        // done, usually it is)
        gpu.settle()?;
        if quads.len() > self.capacity {
            let cap = quads.len().next_power_of_two();
            unsafe {
                self.device.destroy_buffer(self.instances, None);
                self.device.free_memory(self.instances_memory, None);
            }
            let (b, m, p) = host_buffer(
                gpu,
                (cap * std::mem::size_of::<Quad>()) as u64,
                vk::BufferUsageFlags::VERTEX_BUFFER,
            )?;
            (
                self.instances,
                self.instances_memory,
                self.instances_ptr,
                self.capacity,
            ) = (b, m, p as *mut Quad, cap);
        }
        // SAFETY: the buffer holds `capacity` quads; the GPU isn't reading it (settled)
        unsafe { std::ptr::copy_nonoverlapping(quads.as_ptr(), self.instances_ptr, quads.len()) };
        // (frosted panels look through the canvas's map, #1151)
        if quads.iter().any(Quad::is_frosted) {
            // SAFETY: the `quads.len()` quads just written, not read by the GPU yet
            let up = unsafe { std::slice::from_raw_parts_mut(self.instances_ptr, quads.len()) };
            frost_from_canvas(up);
        }
        let d = &self.device;
        let view = unsafe {
            d.create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(frame.image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(vk::Format::B8G8R8A8_UNORM)
                    .subresource_range(COLOR_RANGE),
                None,
            )
        }
        .ctx("vkCreateImageView")?;
        let regions: Vec<vk::BufferImageCopy> = self
            .pending
            .drain(..)
            .map(|[x, y, w, h]| {
                vk::BufferImageCopy::default()
                    .buffer_offset(((y * ATLAS_SIZE + x) * 4) as u64)
                    .buffer_row_length(ATLAS_SIZE)
                    .image_subresource(super::COLOR_LAYERS)
                    .image_offset(vk::Offset3D {
                        x: x as i32,
                        y: y as i32,
                        z: 0,
                    })
                    .image_extent(vk::Extent3D {
                        width: w,
                        height: h,
                        depth: 1,
                    })
            })
            .collect();
        let first = !self.atlas_ready;
        self.atlas_ready = true;
        // the canvas quads sample: bind these pictures (or the atlas, when there's none)
        // (by serial: a new picture can get a destroyed one's handles back)
        for (binding, want, serial) in [
            (
                2,
                canvas.as_ref().map_or(self.atlas_view, |c| c.view),
                canvas.as_ref().map_or(0, |c| c.serial),
            ),
            (
                3,
                second.as_ref().map_or(self.atlas_view, |c| c.view),
                second.as_ref().map_or(0, |c| c.serial),
            ),
        ] {
            let bound = &mut self.bound_canvas[binding as usize - 2];
            if serial == *bound {
                continue;
            }
            let img = [vk::DescriptorImageInfo::default()
                .image_view(want)
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
            // SAFETY: the set isn't in use (each draw waits for the GPU)
            unsafe {
                self.device.update_descriptor_sets(
                    &[vk::WriteDescriptorSet::default()
                        .dst_set(self.set)
                        .dst_binding(binding)
                        .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                        .image_info(&img)],
                    &[],
                )
            };
            *bound = serial;
        }
        let has_canvas = canvas.is_some();
        let pictures: Vec<_> = canvas
            .into_iter()
            .chain(second)
            .map(|c| {
                let regions: Vec<vk::BufferImageCopy> = c
                    .pending
                    .drain(..)
                    .map(|[x, y, w, h]| {
                        vk::BufferImageCopy::default()
                            .buffer_offset((y as u64 * c.width as u64 + x as u64) * 4)
                            .buffer_row_length(c.width)
                            .image_subresource(super::COLOR_LAYERS)
                            .image_offset(vk::Offset3D {
                                x: x as i32,
                                y: y as i32,
                                z: 0,
                            })
                            .image_extent(vk::Extent3D {
                                width: w,
                                height: h,
                                depth: 1,
                            })
                    })
                    .collect();
                let was_ready = c.ready;
                c.ready = true;
                (c.image, vec![(c.staging, regions)], was_ready)
            })
            .collect();
        let mut pictures = pictures;
        if !has_canvas {
            layers = None;
        }
        let fam = gpu.family;
        let (atlas, staging, pipeline, layout, set, instances) = (
            self.atlas,
            self.staging,
            self.pipeline,
            self.layout,
            self.set,
            self.instances,
        );
        let (fw, fh) = (frame.width, frame.height);
        // (Linux: the frame's end goes on its dmabuf for the compositor to wait for, so it's
        // submitted and not waited for here)
        #[cfg(target_os = "linux")]
        let hand_on = self.hand_on && frame.dmabuf.is_some() && gpu.can_hand_on();
        #[cfg(not(target_os = "linux"))]
        let hand_on = false;
        let res = gpu.submit_frame(hand_on, |d, cmd| unsafe {
            // the atlas: cleared the first time, then what's new
            if first || !regions.is_empty() {
                let from = if first {
                    vk::ImageLayout::UNDEFINED
                } else {
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
                };
                Gpu::barrier(
                    d,
                    cmd,
                    atlas,
                    (
                        from,
                        vk::AccessFlags::SHADER_READ,
                        vk::PipelineStageFlags::FRAGMENT_SHADER,
                        vk::QUEUE_FAMILY_IGNORED,
                    ),
                    (
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        vk::AccessFlags::TRANSFER_WRITE,
                        vk::PipelineStageFlags::TRANSFER,
                        vk::QUEUE_FAMILY_IGNORED,
                    ),
                );
                if first {
                    d.cmd_clear_color_image(
                        cmd,
                        atlas,
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        &vk::ClearColorValue { float32: [0.0; 4] },
                        &[COLOR_RANGE],
                    );
                    Gpu::barrier(
                        d,
                        cmd,
                        atlas,
                        (
                            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                            vk::AccessFlags::TRANSFER_WRITE,
                            vk::PipelineStageFlags::TRANSFER,
                            vk::QUEUE_FAMILY_IGNORED,
                        ),
                        (
                            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                            vk::AccessFlags::TRANSFER_WRITE,
                            vk::PipelineStageFlags::TRANSFER,
                            vk::QUEUE_FAMILY_IGNORED,
                        ),
                    );
                }
                if !regions.is_empty() {
                    d.cmd_copy_buffer_to_image(
                        cmd,
                        staging,
                        atlas,
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        &regions,
                    );
                }
                Gpu::barrier(
                    d,
                    cmd,
                    atlas,
                    (
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        vk::AccessFlags::TRANSFER_WRITE,
                        vk::PipelineStageFlags::TRANSFER,
                        vk::QUEUE_FAMILY_IGNORED,
                    ),
                    (
                        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                        vk::AccessFlags::SHADER_READ,
                        vk::PipelineStageFlags::FRAGMENT_SHADER,
                        vk::QUEUE_FAMILY_IGNORED,
                    ),
                );
            }
            // the frame, back from the compositor, drawn, handed back
            Gpu::barrier(
                d,
                cmd,
                frame.image,
                (
                    vk::ImageLayout::UNDEFINED,
                    vk::AccessFlags::empty(),
                    vk::PipelineStageFlags::TOP_OF_PIPE,
                    frame.peer(fam),
                ),
                (
                    vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                    vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                    vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                    fam,
                ),
            );
            let area = vk::Rect2D {
                offset: vk::Offset2D { x: 0, y: 0 },
                extent: vk::Extent2D {
                    width: fw,
                    height: fh,
                },
            };
            // a rendering pass drawing quads[from..to]: the first clears, the second keeps
            let pass = |from: usize, to: usize, load: vk::AttachmentLoadOp| {
                let attach = [vk::RenderingAttachmentInfo::default()
                    .image_view(view)
                    .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                    .load_op(load)
                    .store_op(vk::AttachmentStoreOp::STORE)
                    .clear_value(vk::ClearValue {
                        color: vk::ClearColorValue { float32: clear },
                    })];
                d.cmd_begin_rendering(
                    cmd,
                    &vk::RenderingInfo::default()
                        .render_area(area)
                        .layer_count(1)
                        .color_attachments(&attach),
                );
                d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                d.cmd_set_viewport(
                    cmd,
                    0,
                    &[vk::Viewport {
                        x: 0.0,
                        y: 0.0,
                        width: fw as f32,
                        height: fh as f32,
                        min_depth: 0.0,
                        max_depth: 1.0,
                    }],
                );
                d.cmd_set_scissor(cmd, 0, &[area]);
                d.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    layout,
                    0,
                    &[set],
                    &[],
                );
                // the screen's size, then colour cycling's (see `set_cycle`)
                let mut push = [0u32; 32];
                push[0] = (fw as f32).to_bits();
                push[1] = (fh as f32).to_bits();
                CYCLE.with(|c| push[2..28].copy_from_slice(&c.get()));
                // a Display P3 screen (#398): the interface drawn in P3 numbers, the
                // canvas's pictures (a P3 document's then) as they are
                let p3 = u32::from(crate::screen_p3());
                push[28] = p3;
                push[29] = p3;
                let bytes = std::slice::from_raw_parts(push.as_ptr() as *const u8, 128);
                d.cmd_push_constants(
                    cmd,
                    layout,
                    vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                    0,
                    bytes,
                );
                d.cmd_bind_vertex_buffers(cmd, 0, &[instances], &[0]);
                if to > from {
                    d.cmd_draw(cmd, 4, (to - from) as u32, 0, from as u32);
                }
                d.cmd_end_rendering(cmd);
            };
            // the layers composited on the GPU go into the canvas, after its own changes
            if let Some(comp) = layers.as_deref_mut() {
                comp.record(d, cmd);
                let regions = comp.regions();
                if !regions.is_empty() {
                    pictures[0].1.push((comp.out.buffer, regions));
                }
            }
            // the pictures' changes go up, then they're read by the shader
            for (cimg, copies, was_ready) in &pictures {
                if copies.iter().all(|c| c.1.is_empty()) && *was_ready {
                    continue;
                }
                let from = if *was_ready {
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL
                } else {
                    vk::ImageLayout::UNDEFINED
                };
                Gpu::barrier(
                    d,
                    cmd,
                    *cimg,
                    (
                        from,
                        vk::AccessFlags::SHADER_READ,
                        vk::PipelineStageFlags::FRAGMENT_SHADER,
                        vk::QUEUE_FAMILY_IGNORED,
                    ),
                    (
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        vk::AccessFlags::TRANSFER_WRITE,
                        vk::PipelineStageFlags::TRANSFER,
                        vk::QUEUE_FAMILY_IGNORED,
                    ),
                );
                for (i, (src, regions)) in copies.iter().enumerate() {
                    if regions.is_empty() {
                        continue;
                    }
                    if i > 0 {
                        // (what comes after lands over what came before)
                        Gpu::barrier(
                            d,
                            cmd,
                            *cimg,
                            (
                                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                                vk::AccessFlags::TRANSFER_WRITE,
                                vk::PipelineStageFlags::TRANSFER,
                                vk::QUEUE_FAMILY_IGNORED,
                            ),
                            (
                                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                                vk::AccessFlags::TRANSFER_WRITE,
                                vk::PipelineStageFlags::TRANSFER,
                                vk::QUEUE_FAMILY_IGNORED,
                            ),
                        );
                    }
                    d.cmd_copy_buffer_to_image(
                        cmd,
                        *src,
                        *cimg,
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        regions,
                    );
                }
                Gpu::barrier(
                    d,
                    cmd,
                    *cimg,
                    (
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        vk::AccessFlags::TRANSFER_WRITE,
                        vk::PipelineStageFlags::TRANSFER,
                        vk::QUEUE_FAMILY_IGNORED,
                    ),
                    (
                        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                        vk::AccessFlags::SHADER_READ,
                        vk::PipelineStageFlags::FRAGMENT_SHADER,
                        vk::QUEUE_FAMILY_IGNORED,
                    ),
                );
            }
            pass(0, quads.len(), vk::AttachmentLoadOp::CLEAR);
            Gpu::barrier(
                d,
                cmd,
                frame.image,
                (
                    vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                    vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                    vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                    fam,
                ),
                (
                    frame.rest,
                    vk::AccessFlags::empty(),
                    vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                    frame.peer(fam),
                ),
            );
        });
        match &res {
            // (used by the frame in flight: let go once it's done)
            Ok(()) => gpu.retire(view),
            Err(_) => unsafe { self.device.destroy_image_view(view, None) },
        }
        // a frame that's shown and can't carry its end (Windows' swapchain; Linux without
        // sync files): waited for here, as it's shown next; an off-screen one is waited for
        // by whatever reads it
        #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
        let mut handed = false;
        #[cfg(target_os = "linux")]
        if hand_on && res.is_ok() {
            handed = match (gpu.frame_sync_file(), frame.dmabuf.as_ref()) {
                (Ok(None), _) => true,
                (Ok(Some(sync)), Some(buf)) => super::dmabuf::put_fence(buf, &sync),
                _ => false,
            };
            // (the kernel can't take it: frames are waited for from now on)
            self.hand_on = handed;
        }
        let shown = frame.foreign || frame.rest == vk::ImageLayout::PRESENT_SRC_KHR;
        if res.is_ok() && shown && !handed {
            gpu.settle()?;
        }
        // (tiles the frame reads are taken out once it's done; not submitted, they're lost)
        if res.is_err()
            && let Some(comp) = layers
        {
            comp.reads_lost();
        }
        res
    }
}

impl Drop for Renderer2d {
    fn drop(&mut self) {
        // SAFETY: made by this device, destroyed once, after the GPU is idle
        unsafe {
            let d = &self.device;
            let _ = d.device_wait_idle();
            d.destroy_buffer(self.instances, None);
            d.free_memory(self.instances_memory, None);
            d.destroy_buffer(self.staging, None);
            d.free_memory(self.staging_memory, None);
            d.destroy_sampler(self.sampler, None);
            d.destroy_image_view(self.atlas_view, None);
            d.destroy_image(self.atlas, None);
            d.free_memory(self.atlas_memory, None);
            d.destroy_descriptor_pool(self.pool, None);
            d.destroy_pipeline(self.pipeline, None);
            d.destroy_pipeline_layout(self.layout, None);
            d.destroy_descriptor_set_layout(self.set_layout, None);
        }
    }
}

/// A host-visible, coherent buffer, mapped.
fn host_buffer(
    gpu: &Gpu,
    size: u64,
    usage: vk::BufferUsageFlags,
) -> Result<(vk::Buffer, vk::DeviceMemory, *mut c_void)> {
    let d = &gpu.device;
    unsafe {
        let b = d
            .create_buffer(
                &vk::BufferCreateInfo::default().size(size).usage(usage),
                None,
            )
            .ctx("vkCreateBuffer")?;
        let req = d.get_buffer_memory_requirements(b);
        let ty = gpu
            .memory_type(
                req.memory_type_bits,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            )
            .ok_or(Error::Missing("host-visible memory"))?;
        let m = d
            .allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(ty),
                None,
            )
            .ctx("vkAllocateMemory")?;
        d.bind_buffer_memory(b, m, 0).ctx("vkBindBufferMemory")?;
        let p = d
            .map_memory(m, 0, size, vk::MemoryMapFlags::empty())
            .ctx("vkMapMemory")?;
        Ok((b, m, p))
    }
}

/// The most colours colour cycling takes (the push constants hold 24, beside the screen's
/// colour space).
pub const CYCLE_MAX: usize = 24;

thread_local! {
    /// Colour cycling as the next frames draw it: how many colours, how far round, the
    /// colours (RGB8 packed).
    static CYCLE: std::cell::Cell<[u32; 26]> = const { std::cell::Cell::new([0; 26]) };
}

/// Pixel art's colour cycling for the frames drawn from now on (this thread's renderer):
/// canvas quads marked [`Quad::cycling`] show each of `colours` (at most [`CYCLE_MAX`]) as
/// the one `shift` further round. No colours: none.
pub fn set_cycle(colours: &[[u8; 3]], shift: u32) {
    let mut c = [0u32; 26];
    let n = colours.len().min(CYCLE_MAX);
    c[0] = n as u32;
    c[1] = if n > 0 { shift % n as u32 } else { 0 };
    for (i, rgb) in colours.iter().take(n).enumerate() {
        c[2 + i] = rgb[0] as u32 | (rgb[1] as u32) << 8 | (rgb[2] as u32) << 16;
    }
    CYCLE.with(|x| x.set(c));
}
