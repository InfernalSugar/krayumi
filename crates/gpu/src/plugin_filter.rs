//! A filter plugin run on the GPU (#970): its shader, checked and compiled by
//! `krayumi-plugins` (no loops, no buffers of its own, every index clamped), over a layer's
//! pixels as straight sRGB floats. A run waits at most [`crate::Gpu`]'s five seconds: one
//! that takes longer is an error, and the app switches the plugin off.

use ash::vk;

use super::layers::Buf;
use super::{Ctx, Error, Gpu, Result};

/// The frame's words: width, height, two spare, the four settings.
const FRAME_WORDS: usize = 8;
/// The shader's workgroup side (`@workgroup_size(8, 8)`).
const GROUP: u32 = 8;

/// One filter plugin's pipeline, and the buffers of the last size it ran at.
pub struct PluginFilter {
    device: ash::Device,
    set_layout: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    pipe: vk::Pipeline,
    pool: vk::DescriptorPool,
    set: vk::DescriptorSet,
    frame: Buf,
    sized: Option<Sized>,
}

struct Sized {
    n: usize,
    /// the layer in (written by the CPU), the layer out, its copy for the CPU
    src: Buf,
    dst: Buf,
    back: Buf,
}

impl PluginFilter {
    /// The pipeline for a plugin's compiled shader (`krayumi_plugins::compile_filter`'s
    /// words; its entry point `entry`).
    pub fn new(gpu: &Gpu, spirv: &[u32], entry: &std::ffi::CStr) -> Result<PluginFilter> {
        let d = &gpu.device;
        let storage = vk::BufferUsageFlags::STORAGE_BUFFER;
        let frame = Buf::new(gpu, (FRAME_WORDS * 4) as u64, storage, true)?;
        // SAFETY: plain Vulkan object creation on our device; destroyed in Drop
        unsafe {
            let module = d
                .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(spirv), None)
                .ctx("vkCreateShaderModule")?;
            let bindings: Vec<_> = (0..3)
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
            let stage = vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::COMPUTE)
                .module(module)
                .name(entry);
            let pipe = d
                .create_compute_pipelines(
                    gpu.pipeline_cache,
                    &[vk::ComputePipelineCreateInfo::default()
                        .stage(stage)
                        .layout(layout)],
                    None,
                )
                .map(|p| p[0])
                .map_err(|(_, e)| Error::Vk("vkCreateComputePipelines", e));
            d.destroy_shader_module(module, None);
            let pipe = pipe?;
            let sizes = [vk::DescriptorPoolSize {
                ty: vk::DescriptorType::STORAGE_BUFFER,
                descriptor_count: 3,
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
            let me = PluginFilter {
                device: d.clone(),
                set_layout,
                layout,
                pipe,
                pool,
                set,
                frame,
                sized: None,
            };
            me.write(0, &me.frame);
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

    /// The filter over `px` (`w` × `h`, straight sRGB RGBA 0–1) with its settings `p`: the
    /// new pixels, as they came.
    pub fn run(
        &mut self,
        gpu: &Gpu,
        w: u32,
        h: u32,
        p: [f32; 4],
        px: &[[f32; 4]],
    ) -> Result<Vec<[f32; 4]>> {
        gpu.settle()?;
        let n = w as usize * h as usize;
        if n == 0 || px.len() != n {
            return Err(Error::Missing("a layer to filter"));
        }
        let bytes = (n * 16) as u64;
        if bytes > gpu.max_storage_buffer() {
            return Err(Error::Missing("storage buffers big enough for this canvas"));
        }
        if self.sized.as_ref().is_none_or(|s| s.n != n) {
            self.drop_sized();
            let storage = vk::BufferUsageFlags::STORAGE_BUFFER;
            let sized = Sized {
                n,
                src: Buf::new(gpu, bytes, storage, true)?,
                dst: Buf::new(
                    gpu,
                    bytes,
                    storage | vk::BufferUsageFlags::TRANSFER_SRC,
                    false,
                )?,
                back: Buf::for_reading(gpu, bytes)?,
            };
            self.write(1, &sized.src);
            self.write(2, &sized.dst);
            self.sized = Some(sized);
        }
        let s = self
            .sized
            .as_ref()
            .ok_or(Error::Missing("the filter's buffers"))?;
        let frame: [u32; FRAME_WORDS] = [
            w,
            h,
            0,
            0,
            p[0].to_bits(),
            p[1].to_bits(),
            p[2].to_bits(),
            p[3].to_bits(),
        ];
        // SAFETY: mapped host memory of these sizes
        unsafe {
            std::ptr::copy_nonoverlapping(frame.as_ptr(), self.frame.ptr as *mut u32, FRAME_WORDS);
            std::ptr::copy_nonoverlapping(px.as_ptr() as *const u8, s.src.ptr as *mut u8, n * 16);
        }
        let (layout, set, pipe) = (self.layout, self.set, self.pipe);
        let (dst, back) = (s.dst.buffer, s.back.buffer);
        gpu.run(|d, cmd| unsafe {
            d.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::COMPUTE, layout, 0, &[set], &[]);
            d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipe);
            d.cmd_dispatch(cmd, w.div_ceil(GROUP), h.div_ceil(GROUP), 1);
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
        // SAFETY: mapped host memory of n pixels, written by the GPU (waited for)
        let out = unsafe { std::slice::from_raw_parts(s.back.ptr as *const [f32; 4], n) };
        Ok(out.to_vec())
    }

    fn drop_sized(&mut self) {
        if let Some(s) = self.sized.take() {
            // SAFETY: every submission is waited for
            unsafe {
                let _ = self.device.device_wait_idle();
            }
            for b in [&s.src, &s.dst, &s.back] {
                b.destroy(&self.device);
            }
        }
    }
}

impl Drop for PluginFilter {
    fn drop(&mut self) {
        self.drop_sized();
        // SAFETY: made by this device, destroyed once, after the GPU is idle
        unsafe {
            let d = &self.device;
            let _ = d.device_wait_idle();
            self.frame.destroy(d);
            d.destroy_descriptor_pool(self.pool, None);
            d.destroy_pipeline(self.pipe, None);
            d.destroy_pipeline_layout(self.layout, None);
            d.destroy_descriptor_set_layout(self.set_layout, None);
        }
    }
}
