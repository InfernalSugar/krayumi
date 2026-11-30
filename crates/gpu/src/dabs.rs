//! Brush dabs painted on the GPU, into the [`Compositor`]'s tiles: a stroke's dabs as the brush
//! engine works them out (where, how big, what colour, its texture), painted by a compute
//! shader (`shaders/dabs.wgsl`) with the engine's own arithmetic. The tiles a stroke paints
//! are read back when it ends ([`Compositor::read_tiles`]), so the engine keeps its pixels
//! (undo, saving) without painting a single dab itself.
//!
//! - **A dab** is [`DAB_WORDS`] words, written by the brush engine (`brush::gpu_dabs`); the
//!   layout is the shader's (`D_*` there).
//! - **Pictures** (a tip, a dual tip, a grain) go up once each ([`Compositor::picture`]); a dab
//!   names them by the number that gives.
//! - **Order:** dabs are painted in the order they're given, each tile's in turn, so they
//!   overlap as they do on the CPU.

use std::collections::HashMap;

use ash::vk;

use super::layers::Buf;
use super::{Ctx, Error, Gpu, Result};

const SPIRV: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/dabs.spv"));

/// A dab's words (see `shaders/dabs.wgsl`).
pub const DAB_WORDS: usize = 40;

/// Where a dab's first dual-tip stamp is (a word of the dab), numbered within the stamps it
/// was painted with.
pub(crate) const STAMP_FIRST: usize = 29;

/// No picture (a dab's tip, dual tip or grain word).
pub const NO_PICTURE: u32 = u32::MAX;

/// Most pictures kept (a stroke uses three at most; strokes come and go).
const MAX_PICTURES: usize = 64;

/// The dabs waiting to be painted, and what they need.
#[derive(Default)]
pub(crate) struct Pending {
    pub(crate) dabs: Vec<[u32; DAB_WORDS]>,
    pub(crate) stamps: Vec<[f32; 3]>,
    /// per tile (slot, key): the dabs touching it, in order
    pub(crate) tiles: Vec<(u32, (i32, i32), Vec<u32>)>,
    pub(crate) tile_at: HashMap<u32, usize>,
    /// slots new to this source: cleared before anything's painted
    pub(crate) clear: Vec<u32>,
}

impl Pending {
    pub(crate) fn is_empty(&self) -> bool {
        self.tiles.is_empty() && self.clear.is_empty()
    }
}

/// The dab shader, its buffers, and the pictures it has.
pub(crate) struct Dabs {
    device: ash::Device,
    set_layout: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    pool: vk::DescriptorPool,
    set: vk::DescriptorSet,
    /// jobs, list, dabs, pictures, stamps (host-visible, grown as needed)
    bufs: [Buf; 5],
    /// the atlas the set points at
    atlas: vk::Buffer,
    /// the pictures: id → (number, w, h, bytes); the buffer's copy is made again when one
    /// joins
    pictures: Vec<(u64, u32, u32, Vec<u8>)>,
    pictures_dirty: bool,
    pub(crate) pending: Pending,
}

impl Dabs {
    pub(crate) fn new(gpu: &Gpu, atlas: &Buf) -> Result<Dabs> {
        let d = &gpu.device;
        let storage = vk::BufferUsageFlags::STORAGE_BUFFER;
        let bufs = [
            Buf::new(gpu, 4096, storage, true)?,
            Buf::new(gpu, 4096, storage, true)?,
            Buf::new(gpu, (DAB_WORDS * 4 * 256) as u64, storage, true)?,
            Buf::new(gpu, 4096, storage, true)?,
            Buf::new(gpu, 4096, storage, true)?,
        ];
        unsafe {
            let words = ash::util::read_spv(&mut std::io::Cursor::new(SPIRV))
                .map_err(|_| Error::Missing("the dabs shader"))?;
            let module = d
                .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)
                .ctx("vkCreateShaderModule")?;
            let bindings: Vec<_> = (0..6)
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
                .name(c"main");
            let pipeline = d
                .create_compute_pipelines(
                    vk::PipelineCache::null(),
                    &[vk::ComputePipelineCreateInfo::default()
                        .stage(stage)
                        .layout(layout)],
                    None,
                )
                .map_err(|(_, e)| Error::Vk("vkCreateComputePipelines", e))?[0];
            d.destroy_shader_module(module, None);
            let sizes = [vk::DescriptorPoolSize {
                ty: vk::DescriptorType::STORAGE_BUFFER,
                descriptor_count: 6,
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
            let mut me = Dabs {
                device: d.clone(),
                set_layout,
                layout,
                pipeline,
                pool,
                set,
                bufs,
                atlas: vk::Buffer::null(),
                pictures: Vec::new(),
                pictures_dirty: true,
                pending: Pending::default(),
            };
            me.bind_atlas(atlas);
            for k in 0..5 {
                me.bind(k);
            }
            Ok(me)
        }
    }

    pub(crate) fn bind_atlas(&mut self, atlas: &Buf) {
        if self.atlas == atlas.buffer {
            return;
        }
        self.atlas = atlas.buffer;
        self.write(0, atlas.buffer, atlas.size);
    }

    fn bind(&self, k: usize) {
        self.write(k as u32 + 1, self.bufs[k].buffer, self.bufs[k].size);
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

    /// A picture's number (it goes up with the next painting, if it's new).
    pub(crate) fn picture(&mut self, id: u64, w: u32, h: u32, px: &[u8]) -> u32 {
        if let Some(i) = self.pictures.iter().position(|p| p.0 == id) {
            return i as u32;
        }
        if self.pictures.len() >= MAX_PICTURES && self.pending.is_empty() {
            // (the oldest go, and the others are numbered again: no dab waiting names them,
            // and dabs to come ask for their numbers again)
            self.pictures.drain(..MAX_PICTURES / 2);
        }
        self.pictures.push((id, w, h, px.to_vec()));
        self.pictures_dirty = true;
        (self.pictures.len() - 1) as u32
    }

    /// Whether `numbers` still name the pictures they did (none was dropped meanwhile).
    pub(crate) fn picture_is(&self, n: u32, id: u64) -> bool {
        self.pictures.get(n as usize).is_some_and(|p| p.0 == id)
    }

    /// The buffers made big enough for what's pending (before it's recorded, which can't
    /// make buffers).
    pub(crate) fn reserve(&mut self, gpu: &Gpu) -> Result<()> {
        let p = &self.pending;
        let list_len: usize = p.tiles.iter().map(|t| t.2.len()).sum();
        let sizes = [
            ((1 + p.tiles.len() * 5) * 4) as u64,
            (list_len.max(1) * 4) as u64,
            (p.dabs.len().max(1) * DAB_WORDS * 4) as u64,
            {
                let head = 1 + self.pictures.len() * 3;
                let bytes: usize = self.pictures.iter().map(|p| p.3.len()).sum();
                ((head + bytes.div_ceil(4) + 1) * 4) as u64
            },
            (p.stamps.len().max(1) * 12) as u64,
        ];
        for (k, bytes) in sizes.into_iter().enumerate() {
            if self.bufs[k].size < bytes {
                let b = Buf::new(
                    gpu,
                    bytes.next_power_of_two(),
                    vk::BufferUsageFlags::STORAGE_BUFFER,
                    true,
                )?;
                let old = std::mem::replace(&mut self.bufs[k], b);
                old.destroy(&self.device);
                self.bind(k);
                if k == 3 {
                    self.pictures_dirty = true;
                }
            }
        }
        Ok(())
    }

    /// The pending dabs written into the buffers ([`Dabs::reserve`] made them big enough)
    /// and painted. Returns whether anything was.
    ///
    /// SAFETY: `cmd` is recording on this device; nothing else uses these buffers meanwhile.
    pub(crate) unsafe fn record(
        &mut self,
        d: &ash::Device,
        cmd: vk::CommandBuffer,
        atlas: &Buf,
    ) -> bool {
        if self.pending.is_empty() {
            return false;
        }
        self.bind_atlas(atlas);
        let p = std::mem::take(&mut self.pending);
        if self.pictures_dirty {
            let head = 1 + self.pictures.len() * 3;
            // SAFETY: the buffer holds `head` words and the bytes after them
            let words =
                unsafe { std::slice::from_raw_parts_mut(self.bufs[3].ptr as *mut u32, head) };
            words[0] = self.pictures.len() as u32;
            let mut at = 0u32;
            for (i, (_, w, h, px)) in self.pictures.iter().enumerate() {
                words[1 + i * 3] = at;
                words[2 + i * 3] = *w;
                words[3 + i * 3] = *h;
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        px.as_ptr(),
                        (self.bufs[3].ptr as *mut u8).add(head * 4 + at as usize),
                        px.len(),
                    );
                }
                at += px.len() as u32;
            }
            self.pictures_dirty = false;
        }
        // SAFETY: each buffer was made big enough above
        unsafe {
            let jobs = self.bufs[0].ptr as *mut u32;
            let list = self.bufs[1].ptr as *mut u32;
            *jobs = p.tiles.len() as u32;
            let mut at = 0u32;
            for (i, (slot, (tx, ty), ds)) in p.tiles.iter().enumerate() {
                let j = jobs.add(1 + i * 5);
                *j = *slot;
                *j.add(1) = *tx as u32;
                *j.add(2) = *ty as u32;
                *j.add(3) = at;
                *j.add(4) = ds.len() as u32;
                std::ptr::copy_nonoverlapping(ds.as_ptr(), list.add(at as usize), ds.len());
                at += ds.len() as u32;
            }
            std::ptr::copy_nonoverlapping(
                p.dabs.as_ptr() as *const u32,
                self.bufs[2].ptr as *mut u32,
                p.dabs.len() * DAB_WORDS,
            );
            std::ptr::copy_nonoverlapping(
                p.stamps.as_ptr() as *const f32,
                self.bufs[4].ptr as *mut f32,
                p.stamps.len() * 3,
            );
        }
        let barrier = |src: vk::AccessFlags, dst: vk::AccessFlags, from, to| unsafe {
            d.cmd_pipeline_barrier(
                cmd,
                from,
                to,
                vk::DependencyFlags::empty(),
                &[vk::MemoryBarrier::default()
                    .src_access_mask(src)
                    .dst_access_mask(dst)],
                &[],
                &[],
            )
        };
        // new tiles start clear (the uploads before this, and the last frame's compositing
        // reading the atlas, are done first)
        barrier(
            vk::AccessFlags::TRANSFER_WRITE | vk::AccessFlags::SHADER_READ,
            vk::AccessFlags::TRANSFER_WRITE
                | vk::AccessFlags::SHADER_READ
                | vk::AccessFlags::SHADER_WRITE,
            vk::PipelineStageFlags::TRANSFER | vk::PipelineStageFlags::COMPUTE_SHADER,
            vk::PipelineStageFlags::TRANSFER | vk::PipelineStageFlags::COMPUTE_SHADER,
        );
        unsafe {
            for &slot in &p.clear {
                d.cmd_fill_buffer(
                    cmd,
                    atlas.buffer,
                    slot as u64 * super::layers::TILE_BYTES,
                    super::layers::TILE_BYTES,
                    0,
                );
            }
        }
        if !p.clear.is_empty() {
            barrier(
                vk::AccessFlags::TRANSFER_WRITE,
                vk::AccessFlags::SHADER_READ | vk::AccessFlags::SHADER_WRITE,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::COMPUTE_SHADER,
            );
        }
        if !p.tiles.is_empty() {
            unsafe {
                d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.pipeline);
                d.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::COMPUTE,
                    self.layout,
                    0,
                    &[self.set],
                    &[],
                );
                d.cmd_dispatch(cmd, p.tiles.len() as u32 * 4, 1, 1);
            }
        }
        // what was painted is read next: by the compositing, a copy back, the next dabs
        barrier(
            vk::AccessFlags::SHADER_WRITE,
            vk::AccessFlags::SHADER_READ
                | vk::AccessFlags::SHADER_WRITE
                | vk::AccessFlags::TRANSFER_READ,
            vk::PipelineStageFlags::COMPUTE_SHADER,
            vk::PipelineStageFlags::COMPUTE_SHADER | vk::PipelineStageFlags::TRANSFER,
        );
        true
    }
}

impl Drop for Dabs {
    fn drop(&mut self) {
        // SAFETY: made by this device, destroyed once, after the GPU is idle
        unsafe {
            let d = &self.device;
            let _ = d.device_wait_idle();
            for b in &self.bufs {
                b.destroy(d);
            }
            d.destroy_descriptor_pool(self.pool, None);
            d.destroy_pipeline(self.pipeline, None);
            d.destroy_pipeline_layout(self.layout, None);
            d.destroy_descriptor_set_layout(self.set_layout, None);
        }
    }
}

/// The tiles a dab can paint (as hokusai's `draw_dab_default` finds them): its centre and
/// radius from its words.
pub(crate) fn dab_tiles(w: &[u32; DAB_WORDS]) -> (i32, i32, i32, i32) {
    let (x, y, r) = (
        f32::from_bits(w[0]),
        f32::from_bits(w[1]),
        f32::from_bits(w[2]),
    );
    let r_ext = r + 1.0;
    let ts = super::layers::TILE as i32;
    (
        ((x - r_ext).floor() as i32).div_euclid(ts),
        ((y - r_ext).floor() as i32).div_euclid(ts),
        ((x + r_ext).floor() as i32).div_euclid(ts),
        ((y + r_ext).floor() as i32).div_euclid(ts),
    )
}
