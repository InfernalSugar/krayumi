//! A layer's style made on the GPU (`shaders/style.wgsl`): its stroke, drop shadow and outer
//! glow, from its tiles (and its mask's) in the atlas into another source's tiles, as the
//! brush engine's `style::render` makes them. The compositor runs it
//! ([`crate::Compositor::style`]).

use ash::vk;

use crate::layers::Buf;
use crate::{Ctx, Error, Gpu, Result};

const SPIRV: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/style.spv"));

/// The job's header words before the slot lists (the shader's `J_SLOTS`).
const HEAD: usize = 40;

/// A drop shadow's numbers: colour, opacity, its blur's box radius (0: none), offset (px).
pub type ShadowNumbers = ([f32; 3], f32, u32, (i32, i32));

/// A style the GPU makes: the numbers of a stroke, drop shadow and outer glow (as the brush
/// engine's `LayerStyle::gpu` gives them).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GpuStyle {
    /// how far (px) the style reaches from the paint: the window read around the tiles made
    pub pad: i32,
    /// the stroke: widths outside and inside the edge (0: none), opacity, colour (sRGB 0–1)
    pub out_w: f32,
    pub in_w: f32,
    pub stroke_opacity: f32,
    pub stroke_colour: [f32; 3],
    /// the drop shadow: colour, opacity, its blur's box radius (0: none), offset (px)
    pub shadow: Option<ShadowNumbers>,
    /// the outer glow: colour, its blur's box radius, opacity
    pub glow: Option<([f32; 3], u32, f32)>,
}

/// The style passes, their buffers.
pub(crate) struct Styler {
    device: ash::Device,
    set_layout: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    pixels: vk::Pipeline,
    lines: vk::Pipeline,
    pool: vk::DescriptorPool,
    set: vk::DescriptorSet,
    job: Buf,
    planes: Buf,
    scratch: Buf,
    atlas: vk::Buffer,
}

impl Styler {
    pub(crate) fn new(gpu: &Gpu, atlas: &Buf) -> Result<Styler> {
        let d = &gpu.device;
        let storage = vk::BufferUsageFlags::STORAGE_BUFFER;
        let job = Buf::new(gpu, 4096, storage, true)?;
        let planes = Buf::new(gpu, 4096, storage, false)?;
        let scratch = Buf::new(gpu, 4096, storage, false)?;
        // SAFETY: made on this device; the module, layouts and pool live as long as `Styler`
        unsafe {
            let words = ash::util::read_spv(&mut std::io::Cursor::new(SPIRV))
                .map_err(|_| Error::Missing("the style shader"))?;
            let module = d
                .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)
                .ctx("vkCreateShaderModule")?;
            let bindings: Vec<_> = (0..4)
                .map(|b| {
                    vk::DescriptorSetLayoutBinding::default()
                        .binding(b)
                        .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                        .descriptor_count(1)
                        .stage_flags(vk::ShaderStageFlags::COMPUTE)
                })
                .collect();
            let set_layout = d
                .create_descriptor_set_layout(
                    &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                    None,
                )
                .ctx("vkCreateDescriptorSetLayout")?;
            let set_layouts = [set_layout];
            let push = [vk::PushConstantRange::default()
                .stage_flags(vk::ShaderStageFlags::COMPUTE)
                .offset(0)
                .size(8)];
            let layout = d
                .create_pipeline_layout(
                    &vk::PipelineLayoutCreateInfo::default()
                        .set_layouts(&set_layouts)
                        .push_constant_ranges(&push),
                    None,
                )
                .ctx("vkCreatePipelineLayout")?;
            let make = |entry: &std::ffi::CStr| {
                let stage = vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::COMPUTE)
                    .module(module)
                    .name(entry);
                d.create_compute_pipelines(
                    gpu.pipeline_cache,
                    &[vk::ComputePipelineCreateInfo::default()
                        .stage(stage)
                        .layout(layout)],
                    None,
                )
                .map(|p| p[0])
                .map_err(|(_, e)| Error::Vk("vkCreateComputePipelines", e))
            };
            let pixels = make(c"pixels")?;
            let lines = make(c"lines")?;
            d.destroy_shader_module(module, None);
            let sizes = [vk::DescriptorPoolSize {
                ty: vk::DescriptorType::STORAGE_BUFFER,
                descriptor_count: 4,
            }];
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
            let me = Styler {
                device: d.clone(),
                set_layout,
                layout,
                pixels,
                lines,
                pool,
                set,
                job,
                planes,
                scratch,
                atlas: atlas.buffer,
            };
            me.write(0, atlas.buffer, atlas.size);
            me.write(1, me.job.buffer, me.job.size);
            me.write(2, me.planes.buffer, me.planes.size);
            me.write(3, me.scratch.buffer, me.scratch.size);
            Ok(me)
        }
    }

    fn write(&self, binding: u32, buffer: vk::Buffer, size: u64) {
        let info = [vk::DescriptorBufferInfo::default()
            .buffer(buffer)
            .offset(0)
            .range(size)];
        // SAFETY: the set isn't in use (every submission is waited for)
        unsafe {
            self.device.update_descriptor_sets(
                &[vk::WriteDescriptorSet::default()
                    .dst_set(self.set)
                    .dst_binding(binding)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .buffer_info(&info)],
                &[],
            )
        };
    }

    /// The atlas the set reads and writes (it may have grown).
    pub(crate) fn bind_atlas(&mut self, atlas: &Buf) {
        if self.atlas != atlas.buffer {
            self.atlas = atlas.buffer;
            self.write(0, atlas.buffer, atlas.size);
        }
    }

    /// A job made ready: the window (canvas px: x0, y0, w, h, and its tiles: tx0, ty0, w, h),
    /// the tiles made (tx0, ty0, w, h), the style, and the slots: the layer's tiles in the
    /// window, its mask's (or none), the tiles made. Its buffers grown to it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare(
        &mut self,
        gpu: &Gpu,
        window: (i32, i32, u32, u32),
        wtiles: (i32, i32, u32, u32),
        otiles: (i32, i32, u32, u32),
        style: &GpuStyle,
        layer: &[u32],
        mask: Option<&[u32]>,
        out: &[u32],
    ) -> Result<()> {
        // (the last frame may still use what's written or let go here)
        gpu.settle()?;
        let (ww, wh) = (window.2 as u64, window.3 as u64);
        let words = HEAD + 2 * layer.len() + out.len();
        let need = [
            (words * 4) as u64,
            ww * wh * 5 * 4,
            ww.max(wh) * (4 * ww.max(wh) + 1) * 4,
        ];
        for (k, bytes) in need.into_iter().enumerate() {
            let have = [self.job.size, self.planes.size, self.scratch.size][k];
            if have >= bytes {
                continue;
            }
            let b = Buf::new(
                gpu,
                bytes.next_power_of_two(),
                vk::BufferUsageFlags::STORAGE_BUFFER,
                k == 0,
            )?;
            let old = match k {
                0 => std::mem::replace(&mut self.job, b),
                1 => std::mem::replace(&mut self.planes, b),
                _ => std::mem::replace(&mut self.scratch, b),
            };
            old.destroy(&self.device);
            let (buf, size) = match k {
                0 => (self.job.buffer, self.job.size),
                1 => (self.planes.buffer, self.planes.size),
                _ => (self.scratch.buffer, self.scratch.size),
            };
            self.write(k as u32 + 1, buf, size);
        }
        let f = |v: f32| v.to_bits();
        let mut w = vec![0u32; words];
        w[0] = window.0 as u32;
        w[1] = window.1 as u32;
        w[2] = window.2;
        w[3] = window.3;
        w[4] = wtiles.0 as u32;
        w[5] = wtiles.1 as u32;
        w[6] = wtiles.2;
        w[7] = wtiles.3;
        w[8] = otiles.0 as u32;
        w[9] = otiles.1 as u32;
        w[10] = otiles.2;
        w[11] = otiles.3;
        let mut flags = 0;
        if style.out_w > 0.0 {
            flags |= 1;
        }
        if style.in_w > 0.0 {
            flags |= 2;
        }
        if style.shadow.is_some() {
            flags |= 4;
        }
        if style.glow.is_some() {
            flags |= 8;
        }
        if mask.is_some() {
            flags |= 16;
        }
        w[12] = flags;
        w[13] = f(style.out_w);
        w[14] = f(style.in_w);
        w[15] = f(style.stroke_opacity);
        for k in 0..3 {
            w[16 + k] = f(style.stroke_colour[k]);
        }
        if let Some((c, op, r, (ox, oy))) = style.shadow {
            for k in 0..3 {
                w[19 + k] = f(c[k]);
            }
            w[22] = f(op);
            w[23] = r;
            w[24] = ox as u32;
            w[25] = oy as u32;
        }
        if let Some((c, r, op)) = style.glow {
            for k in 0..3 {
                w[26 + k] = f(c[k]);
            }
            w[29] = r;
            w[30] = f(op);
        }
        let n = layer.len();
        w[HEAD..HEAD + n].copy_from_slice(layer);
        match mask {
            Some(m) => w[HEAD + n..HEAD + 2 * n].copy_from_slice(m),
            None => w[HEAD + n..HEAD + 2 * n].fill(u32::MAX),
        }
        w[HEAD + 2 * n..].copy_from_slice(out);
        // SAFETY: the mapped buffer holds `words` words (grown above); not in use
        unsafe {
            std::ptr::copy_nonoverlapping(w.as_ptr(), self.job.ptr as *mut u32, words);
        }
        Ok(())
    }

    /// The prepared job's passes recorded into `cmd`: coverage, the distances, the stroke,
    /// the blurs, then the tiles made.
    ///
    /// SAFETY: `cmd` is recording on this device; the buffers hold the prepared job.
    pub(crate) unsafe fn record(
        &self,
        d: &ash::Device,
        cmd: vk::CommandBuffer,
        window: (u32, u32),
        out_tiles: u32,
        style: &GpuStyle,
    ) {
        let (ww, wh) = window;
        let px_groups = (ww * wh).div_ceil(256);
        let line_groups = ww.max(wh).div_ceil(64);
        let barrier = || unsafe {
            d.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::DependencyFlags::empty(),
                &[vk::MemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::SHADER_WRITE)
                    .dst_access_mask(vk::AccessFlags::SHADER_READ | vk::AccessFlags::SHADER_WRITE)],
                &[],
                &[],
            )
        };
        let run = |pipeline: vk::Pipeline, pass: u32, plane: u32, groups: u32| unsafe {
            d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipeline);
            d.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::COMPUTE,
                self.layout,
                0,
                &[self.set],
                &[],
            );
            let pc = [pass, plane];
            let bytes: &[u8] = std::slice::from_raw_parts(pc.as_ptr() as *const u8, 8);
            d.cmd_push_constants(cmd, self.layout, vk::ShaderStageFlags::COMPUTE, 0, bytes);
            d.cmd_dispatch(cmd, groups.max(1), 1, 1);
            barrier();
        };
        let stroke = style.out_w > 0.0 || style.in_w > 0.0;
        run(self.pixels, 0, 0, px_groups);
        if stroke {
            run(self.pixels, 1, 0, px_groups);
            run(self.lines, 2, 0, line_groups);
            run(self.lines, 3, 0, line_groups);
        }
        run(self.pixels, 4, 0, px_groups);
        let blurs = [
            (3u32, style.shadow.map_or(0, |s| s.2)),
            (4u32, style.glow.map_or(0, |g| g.1)),
        ];
        for (plane, r) in blurs {
            if r == 0 {
                continue;
            }
            for _ in 0..3 {
                run(self.lines, 5, plane, line_groups);
                run(self.lines, 6, plane, line_groups);
            }
        }
        run(self.pixels, 7, 0, (out_tiles * 4096).div_ceil(256));
    }
}

impl Drop for Styler {
    fn drop(&mut self) {
        // SAFETY: made by this device, destroyed once, after the GPU is idle
        unsafe {
            let d = &self.device;
            let _ = d.device_wait_idle();
            self.job.destroy(d);
            self.planes.destroy(d);
            self.scratch.destroy(d);
            d.destroy_descriptor_pool(self.pool, None);
            d.destroy_pipeline(self.pixels, None);
            d.destroy_pipeline(self.lines, None);
            d.destroy_pipeline_layout(self.layout, None);
            d.destroy_descriptor_set_layout(self.set_layout, None);
        }
    }
}
