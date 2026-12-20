//! Adjust previews on the GPU (`shaders/adjust.wgsl`): a layer's pixels blurred and
//! colour-changed with the brush engine's own arithmetic, so a 4K blur or hue change
//! follows a slider's drag. The layer goes up once ([`Adjuster::set_source`]); each change
//! of the settings runs the passes and reads the pixels back ([`Adjuster::run`]).

use ash::vk;

use super::layers::Buf;
use super::{Ctx, Error, Gpu, Result};

const SPIRV: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/adjust.spv"));

/// Words in the shader's `Params`.
const PARAM_WORDS: usize = 12;
/// The tables' words: tone 3×256, balance 3×256, gradient map 256×3.
const TABLE_WORDS: usize = 768 * 3;
/// Pixels each blur invocation slides over (the shader's `RUN`).
const RUN: u32 = 16;
/// Invocations a workgroup.
const GROUP: u32 = 64;

/// One preview's settings (as `brush::adjust::ColourAdjust`, the blur as its box radius).
#[derive(Debug, Clone, Copy, Default)]
pub struct AdjustJob<'a> {
    /// box blur radius, px (0: no blur); three box blurs across then down
    pub blur_radius: u32,
    /// whether the colours change at all (hue … gradient map)
    pub colour: bool,
    pub hue: f32,
    pub saturation: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub recolour: Option<[f32; 3]>,
    pub tone: Option<&'a [[u8; 256]; 3]>,
    pub balance: Option<(&'a [[u8; 256]; 3], bool)>,
    pub map: Option<&'a [[u8; 3]; 256]>,
}

/// The adjust passes, and the buffers for the layer being adjusted.
pub struct Adjuster {
    device: ash::Device,
    set_layout: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    /// load, blur across, blur down, finish
    pipes: [vk::Pipeline; 4],
    pool: vk::DescriptorPool,
    set: vk::DescriptorSet,
    params: Buf,
    srgb: Buf,
    tables: Buf,
    /// the layer's: its pixels (packed), two float pictures, the result (packed)
    sized: Option<Sized>,
    /// the layer up now (the caller's key) and its size
    source: Option<(u64, u32, u32)>,
}

struct Sized {
    n: usize,
    /// the layer's pixels, sent up through `stage` into `src` (on the GPU)
    stage: Buf,
    src: Buf,
    a: Buf,
    b: Buf,
    /// the result on the GPU, copied into `back` for the CPU
    dst: Buf,
    back: Buf,
}

impl Adjuster {
    /// The passes, with the brush engine's linear fix15 → sRGB table (32769 values).
    pub fn new(gpu: &Gpu, srgb_table: &[f32]) -> Result<Adjuster> {
        let d = &gpu.device;
        let storage = vk::BufferUsageFlags::STORAGE_BUFFER;
        let params = Buf::new(gpu, (PARAM_WORDS * 4) as u64, storage, true)?;
        let srgb = Buf::new(gpu, (srgb_table.len().max(1) * 4) as u64, storage, true)?;
        let tables = Buf::new(gpu, (TABLE_WORDS * 4) as u64, storage, true)?;
        // SAFETY: mapped host memory of these sizes
        unsafe {
            std::ptr::copy_nonoverlapping(
                srgb_table.as_ptr(),
                srgb.ptr as *mut f32,
                srgb_table.len(),
            );
        }
        unsafe {
            let words = ash::util::read_spv(&mut std::io::Cursor::new(SPIRV))
                .map_err(|_| Error::Missing("the adjust shader"))?;
            let module = d
                .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)
                .ctx("vkCreateShaderModule")?;
            let bindings: Vec<_> = (0..7)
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
            let layout = d
                .create_pipeline_layout(
                    &vk::PipelineLayoutCreateInfo::default().set_layouts(&set_layouts),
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
            let pipes = [
                make(c"load")?,
                make(c"blur_h")?,
                make(c"blur_v")?,
                make(c"finish")?,
            ];
            d.destroy_shader_module(module, None);
            let sizes = [vk::DescriptorPoolSize {
                ty: vk::DescriptorType::STORAGE_BUFFER,
                descriptor_count: 7,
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
            let me = Adjuster {
                device: d.clone(),
                set_layout,
                layout,
                pipes,
                pool,
                set,
                params,
                srgb,
                tables,
                sized: None,
                source: None,
            };
            me.write(0, &me.params);
            me.write(1, &me.srgb);
            me.write(2, &me.tables);
            Ok(me)
        }
    }

    fn write(&self, binding: u32, buf: &Buf) {
        let info = [vk::DescriptorBufferInfo::default()
            .buffer(buf.buffer)
            .offset(0)
            .range(buf.size)];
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

    /// Whether the layer `key` is up already (no need to send it again).
    pub fn has_source(&self, key: u64) -> bool {
        self.source.is_some_and(|s| s.0 == key)
    }

    /// The layer to adjust (`w` × `h`, premultiplied linear fix15 RGBA), under `key`.
    pub fn set_source(
        &mut self,
        gpu: &Gpu,
        key: u64,
        w: u32,
        h: u32,
        px: &[[u16; 4]],
    ) -> Result<()> {
        // (the last frame may still use what's written here)
        gpu.settle()?;
        let n = w as usize * h as usize;
        if n == 0 || px.len() != n {
            return Err(Error::Missing("a layer to adjust"));
        }
        // (its float pictures, 16 bytes a pixel, must fit what a shader may see)
        if (n as u64) * 16 > gpu.max_storage_buffer() {
            return Err(Error::Missing("storage buffers big enough for this canvas"));
        }
        if self.sized.as_ref().is_none_or(|s| s.n < n) {
            self.drop_sized();
            let storage = vk::BufferUsageFlags::STORAGE_BUFFER;
            let src_use = storage | vk::BufferUsageFlags::TRANSFER_DST;
            let dst_use = storage | vk::BufferUsageFlags::TRANSFER_SRC;
            let bytes = (n * 8) as u64;
            let sized = Sized {
                n,
                stage: Buf::new(gpu, bytes, vk::BufferUsageFlags::TRANSFER_SRC, true)?,
                src: Buf::new(gpu, bytes, src_use, false)?,
                a: Buf::new(gpu, (n * 16) as u64, storage, false)?,
                b: Buf::new(gpu, (n * 16) as u64, storage, false)?,
                dst: Buf::new(gpu, bytes, dst_use, false)?,
                // (read by the CPU: cached memory where there is some)
                back: Buf::for_reading(gpu, bytes)?,
            };
            for (b, buf) in [
                (3, &sized.src),
                (4, &sized.a),
                (5, &sized.b),
                (6, &sized.dst),
            ] {
                self.write(b, buf);
            }
            self.sized = Some(sized);
        }
        let s = self
            .sized
            .as_ref()
            .ok_or(Error::Missing("the adjustment's buffers"))?;
        // SAFETY: mapped host memory of at least n pixels
        unsafe {
            std::ptr::copy_nonoverlapping(px.as_ptr() as *const u8, s.stage.ptr as *mut u8, n * 8);
        }
        let (stage, src, bytes) = (s.stage.buffer, s.src.buffer, (n * 8) as u64);
        gpu.run(|d, cmd| unsafe {
            d.cmd_copy_buffer(cmd, stage, src, &[vk::BufferCopy::default().size(bytes)]);
        })?;
        self.source = Some((key, w, h));
        Ok(())
    }

    /// The layer up now with `job` applied (premultiplied linear fix15 RGBA, its size).
    pub fn run(&mut self, gpu: &Gpu, job: &AdjustJob) -> Result<Vec<[u16; 4]>> {
        self.run_with(gpu, job, |px| px.to_vec())
    }

    /// [`Adjuster::run`], the pixels lent to `read` where the GPU left them (no copy).
    pub fn run_with<R>(
        &mut self,
        gpu: &Gpu,
        job: &AdjustJob,
        read: impl FnOnce(&[[u16; 4]]) -> R,
    ) -> Result<R> {
        // (the last frame may still use what's written here)
        gpu.settle()?;
        let Some((_, w, h)) = self.source else {
            return Err(Error::Missing("a layer to adjust"));
        };
        let s = self
            .sized
            .as_ref()
            .ok_or(Error::Missing("the adjustment's buffers"))?;
        let n = w as usize * h as usize;
        let mut flags = 0u32;
        if job.blur_radius > 0 {
            flags |= 1;
        }
        if job.colour {
            flags |= 2;
        }
        if job.recolour.is_some() {
            flags |= 4;
        }
        let mut tables = vec![0u32; TABLE_WORDS];
        if let Some((t, keep)) = job.balance {
            flags |= 8 | if keep { 16 } else { 0 };
            for (k, ch) in t.iter().enumerate() {
                for (i, v) in ch.iter().enumerate() {
                    tables[768 + k * 256 + i] = *v as u32;
                }
            }
        }
        if let Some(t) = job.tone {
            flags |= 32;
            for (k, ch) in t.iter().enumerate() {
                for (i, v) in ch.iter().enumerate() {
                    tables[k * 256 + i] = *v as u32;
                }
            }
        }
        if let Some(m) = job.map {
            flags |= 64;
            for (i, c) in m.iter().enumerate() {
                for k in 0..3 {
                    tables[1536 + i * 3 + k] = c[k] as u32;
                }
            }
        }
        let rc = job.recolour.unwrap_or([0.0; 3]);
        let params: [u32; PARAM_WORDS] = [
            w,
            h,
            job.blur_radius,
            flags,
            job.hue.to_bits(),
            job.saturation.to_bits(),
            job.brightness.to_bits(),
            job.contrast.to_bits(),
            rc[0].to_bits(),
            rc[1].to_bits(),
            rc[2].to_bits(),
            0,
        ];
        // SAFETY: mapped host memory of these sizes
        unsafe {
            std::ptr::copy_nonoverlapping(
                params.as_ptr(),
                self.params.ptr as *mut u32,
                PARAM_WORDS,
            );
            std::ptr::copy_nonoverlapping(
                tables.as_ptr(),
                self.tables.ptr as *mut u32,
                TABLE_WORDS,
            );
        }
        let (layout, set, pipes) = (self.layout, self.set, self.pipes);
        let (dst, back, bytes) = (s.dst.buffer, s.back.buffer, (n * 8) as u64);
        let groups = (n as u32).div_ceil(GROUP);
        let flat = (groups.min(65535), groups.div_ceil(65535));
        let blur = job.blur_radius > 0;
        gpu.run(|d, cmd| unsafe {
            let between = |d: &ash::Device| {
                d.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::COMPUTE_SHADER,
                    vk::PipelineStageFlags::COMPUTE_SHADER,
                    vk::DependencyFlags::empty(),
                    &[vk::MemoryBarrier::default()
                        .src_access_mask(vk::AccessFlags::SHADER_WRITE)
                        .dst_access_mask(
                            vk::AccessFlags::SHADER_READ | vk::AccessFlags::SHADER_WRITE,
                        )],
                    &[],
                    &[],
                );
            };
            // (the layer copied up by `set_source`, in an earlier submission: its transfer
            // write made visible to the shaders that read it; a fence alone doesn't, and a
            // driver that keeps it cached shows a blank preview, #1138)
            d.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::DependencyFlags::empty(),
                &[vk::MemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                    .dst_access_mask(vk::AccessFlags::SHADER_READ)],
                &[],
                &[],
            );
            d.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::COMPUTE, layout, 0, &[set], &[]);
            if blur {
                d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipes[0]);
                d.cmd_dispatch(cmd, flat.0, flat.1, 1);
                for _ in 0..3 {
                    between(d);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipes[1]);
                    d.cmd_dispatch(cmd, w.div_ceil(RUN).div_ceil(GROUP), h, 1);
                    between(d);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipes[2]);
                    d.cmd_dispatch(cmd, w.div_ceil(GROUP), h.div_ceil(RUN), 1);
                }
                between(d);
            }
            d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipes[3]);
            d.cmd_dispatch(cmd, flat.0, flat.1, 1);
            d.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[vk::MemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::SHADER_WRITE)
                    .dst_access_mask(vk::AccessFlags::TRANSFER_READ)],
                &[],
                &[],
            );
            d.cmd_copy_buffer(cmd, dst, back, &[vk::BufferCopy::default().size(bytes)]);
            d.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::HOST,
                vk::DependencyFlags::empty(),
                &[vk::MemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                    .dst_access_mask(vk::AccessFlags::HOST_READ)],
                &[],
                &[],
            );
        })?;
        s.back.invalidate(&self.device);
        // SAFETY: mapped host memory of at least n pixels (8-byte aligned: a mapping is),
        // written by the GPU (waited for), not written again while it's lent
        let px = unsafe { std::slice::from_raw_parts(s.back.ptr as *const [u16; 4], n) };
        Ok(read(px))
    }

    fn drop_sized(&mut self) {
        if let Some(s) = self.sized.take() {
            // SAFETY: every submission is waited for
            unsafe {
                let _ = self.device.device_wait_idle();
            }
            for b in [&s.stage, &s.src, &s.a, &s.b, &s.dst, &s.back] {
                b.destroy(&self.device);
            }
        }
        self.source = None;
    }
}

impl Drop for Adjuster {
    fn drop(&mut self) {
        self.drop_sized();
        // SAFETY: made by this device, destroyed once, after the GPU is idle
        unsafe {
            let d = &self.device;
            let _ = d.device_wait_idle();
            for b in [&self.params, &self.srgb, &self.tables] {
                b.destroy(d);
            }
            d.destroy_descriptor_pool(self.pool, None);
            for p in self.pipes {
                d.destroy_pipeline(p, None);
            }
            d.destroy_pipeline_layout(self.layout, None);
            d.destroy_descriptor_set_layout(self.set_layout, None);
        }
    }
}
