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
pub const DAB_WORDS: usize = 46;

/// A smudging dab's smudging's words (the shader's `SMUDGE_WORDS`).
pub const SMUDGE_WORDS: usize = 24;

/// Where a dab names its smudging, and a smudging names its first pigment pixel (words).
pub(crate) const D_SMUDGE: usize = 34;
/// A dab's flags word, and its smudging flag (the shader's `D_FLAGS`, `F_SMUDGE`).
const D_FLAGS: usize = 14;
const F_SMUDGE: u32 = 512;
/// dabs only the one-at-a-time pass paints: a smear dab reading the paint under it, a
/// Deform step (see the shader's `warp`)
const F_PICK: u32 = 8192;
const F_WARP: u32 = 16384;
const S_WARP: u32 = 512;
/// A smudging's flags (its first word): it reads (both set), with the pigment sampler.
const S_UPDATE: u32 = 2;
const S_SAMPLE: u32 = 4;
const S_PIGMENT: u32 = 8;
/// A smudging stroke with a dab (or a read) wider than this across is painted a dab at a
/// time over the whole GPU (`wide_*`), not by the `smudge` pass's one workgroup.
const WIDE_PX: f32 = 96.0;
/// The `wide_*` passes' words before the read's sums (the dab's paint, then which dab).
const WIDE_SUMS: usize = 12;
pub(crate) const S_FIRST: usize = 5;

/// Pens whose smudge buckets are kept (a stroke's symmetry copies times its strands).
const PENS: usize = 4096;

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
    /// smudging dabs' smudging and the pixels their pigment reads take; and the source
    /// they're on (smudging dabs are painted one after another, by the `smudge` pass)
    pub(crate) smudge: Vec<[u32; SMUDGE_WORDS]>,
    pub(crate) samples: Vec<[u32; 4]>,
    pub(crate) seq: Option<u64>,
    /// the source the dabs waiting are for
    pub(crate) source: Option<u64>,
    /// a blend stroke's buffer laid over the layer as it was, after the dabs (the `lay`
    /// pass): each tile's slots (out, buffer, before, dual mask), and the mode, opacity and
    /// flags they're laid with
    pub(crate) lays: Vec<[u32; 4]>,
    pub(crate) lay_head: [u32; 3],
}

impl Pending {
    pub(crate) fn is_empty(&self) -> bool {
        self.tiles.is_empty() && self.clear.is_empty() && self.seq.is_none() && self.lays.is_empty()
    }
}

/// The source the one-at-a-time pass paints: its tiles' slots, the picture's tiles across
/// and down, and the tile its first one is (a window on an endless page's origin).
pub(crate) type SeqSlots<'a> = (&'a [u32], u32, u32, (i32, i32));

/// The dab shader, its buffers, and the pictures it has.
pub(crate) struct Dabs {
    device: ash::Device,
    set_layout: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    /// the `smudge` pass (none on a GPU whose workgroups can't be 1024 invocations)
    smudge: Option<vk::Pipeline>,
    /// the `lay` pass (blend strokes)
    lay: vk::Pipeline,
    /// its jobs (binding 14, the shader's `lays`)
    lays: Buf,
    /// the wide smudging passes: `wide_read`, `wide_dab`, `wide_paint`
    wide: [vk::Pipeline; 5],
    pool: vk::DescriptorPool,
    set: vk::DescriptorSet,
    /// jobs, list, dabs, pictures, stamps, smudging, pigment pixels, buckets, the smudge
    /// pass's dabs and tiles, the wide passes' dab and sums (host-visible, grown as needed)
    bufs: [Buf; 10],
    /// what strokes are held inside (binding 11, the shader's `clip`): the canvas's width,
    /// height and whether it's on, then a byte a pixel; and a mark of the bytes it has
    clip: Buf,
    clip_mark: Option<u64>,
    /// dabs held in later, whole ([`Dabs::set_hold_later`])
    hold_later: bool,
    /// what clone dabs copy from (binding 12, the shader's `csrc`): tiles across and down,
    /// whether there's one, then each tile's slot
    csrc: Buf,
    /// what Deform steps read before they write (binding 13, the shader's `scratch`): a
    /// step's area and margin, 16 bytes a pixel
    scratch: Buf,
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
            Buf::new(gpu, 4096, storage, true)?,
            Buf::new(gpu, 4096, storage, true)?,
            Buf::new(gpu, (PENS * 8 * 4) as u64, storage, true)?,
            Buf::new(gpu, 4096, storage, true)?,
            // (its dab is written by the command buffer, before each dab's passes)
            Buf::new(
                gpu,
                4096,
                storage | vk::BufferUsageFlags::TRANSFER_DST,
                true,
            )?,
        ];
        // (every bucket empty to begin with; the wide passes' sums too)
        unsafe {
            std::ptr::write_bytes(bufs[7].ptr as *mut u8, 0, PENS * 8 * 4);
            std::ptr::write_bytes(bufs[9].ptr as *mut u8, 0, 4096);
        }
        unsafe {
            let words = ash::util::read_spv(&mut std::io::Cursor::new(SPIRV))
                .map_err(|_| Error::Missing("the dabs shader"))?;
            let module = d
                .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)
                .ctx("vkCreateShaderModule")?;
            let bindings: Vec<_> = (0..15)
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
            let pipeline = make(c"main")?;
            let limits = gpu
                .instance
                .get_physical_device_properties(gpu.physical)
                .limits;
            let smudge = (limits.max_compute_work_group_invocations >= 1024
                && limits.max_compute_work_group_size[0] >= 1024)
                .then(|| make(c"smudge"))
                .transpose()?;
            let lay = make(c"lay")?;
            let wide = [
                make(c"wide_read")?,
                make(c"wide_dab")?,
                make(c"wide_paint")?,
                make(c"wide_warp_copy")?,
                make(c"wide_warp_write")?,
            ];
            d.destroy_shader_module(module, None);
            let sizes = [vk::DescriptorPoolSize {
                ty: vk::DescriptorType::STORAGE_BUFFER,
                descriptor_count: 15,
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
            let clip = Buf::new(gpu, 4096, storage, true)?;
            std::ptr::write_bytes(clip.ptr as *mut u8, 0, 16);
            let csrc = Buf::new(gpu, 4096, storage, true)?;
            std::ptr::write_bytes(csrc.ptr as *mut u8, 0, 16);
            let scratch = Buf::new(gpu, 4096, storage, false)?;
            let lays = Buf::new(gpu, 4096, storage, true)?;
            std::ptr::write_bytes(lays.ptr as *mut u8, 0, 16);
            let mut me = Dabs {
                device: d.clone(),
                clip,
                clip_mark: None,
                hold_later: false,
                csrc,
                scratch,
                lay,
                lays,
                set_layout,
                layout,
                pipeline,
                smudge,
                wide,
                pool,
                set,
                bufs,
                atlas: vk::Buffer::null(),
                pictures: Vec::new(),
                pictures_dirty: true,
                pending: Pending::default(),
            };
            me.bind_atlas(atlas);
            for k in 0..10 {
                me.bind(k);
            }
            me.write(11, me.clip.buffer, me.clip.size);
            me.write(12, me.csrc.buffer, me.csrc.size);
            me.write(13, me.scratch.buffer, me.scratch.size);
            me.write(14, me.lays.buffer, me.lays.size);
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

    /// What the dabs painted from now on are held inside: `w`×`h` bytes (the canvas's size; 255
    /// in, 0 out, between on a feathered edge), or nothing. Not while dabs wait to be painted
    /// held otherwise (Err: those are painted first).
    pub(crate) fn set_clip(
        &mut self,
        gpu: &Gpu,
        clip: Option<(u32, u32, &[u8])>,
    ) -> Result<Option<u64>> {
        let mark = clip.map(|(w, h, px)| clip_mark(w, h, px));
        if mark == self.clip_mark {
            return Ok(mark);
        }
        // (the last frame may still read the clip: it's written once it's done)
        gpu.settle()?;
        if !self.pending.is_empty() {
            return Err(Error::Missing("the GPU (dabs held in otherwise waiting)"));
        }
        let Some((w, h, px)) = clip else {
            self.hold_later = false;
            // SAFETY: the buffer holds its header; the set isn't in use (the last frame is
            // settled first)
            unsafe { std::ptr::write_bytes(self.clip.ptr as *mut u8, 0, 16) };
            self.clip_mark = None;
            return Ok(None);
        };
        if px.len() != (w as usize) * (h as usize) {
            return Err(Error::Missing("what the stroke is held inside"));
        }
        let bytes = (16 + px.len()).div_ceil(4) as u64 * 4;
        if self.clip.size < bytes {
            let b = Buf::new(
                gpu,
                bytes.next_power_of_two(),
                vk::BufferUsageFlags::STORAGE_BUFFER,
                true,
            )?;
            let old = std::mem::replace(&mut self.clip, b);
            old.destroy(&self.device);
            self.write(11, self.clip.buffer, self.clip.size);
        }
        // SAFETY: made big enough above; not in use (as above)
        unsafe {
            let head = [w, h, 1, self.hold_later as u32];
            std::ptr::copy_nonoverlapping(head.as_ptr() as *const u8, self.clip.ptr as *mut u8, 16);
            std::ptr::copy_nonoverlapping(
                px.as_ptr(),
                (self.clip.ptr as *mut u8).add(16),
                px.len(),
            );
        }
        self.clip_mark = mark;
        Ok(mark)
    }

    /// What clone dabs copy from: a source's tiles (`tiles_x` across, `tiles_y` down, each
    /// one's slot or NONE), or nothing. Not while dabs wait to be painted (they're painted
    /// with the table as it is when they are: [`Dabs::refresh_clone`]).
    pub(crate) fn set_clone(&mut self, gpu: &Gpu, table: Option<(u32, u32, &[u32])>) -> Result<()> {
        // (the last frame may still read the table: it's written once it's done)
        gpu.settle()?;
        let words = table.map_or(4, |t| 4 + t.2.len());
        let bytes = (words * 4) as u64;
        if self.csrc.size < bytes {
            let b = Buf::new(
                gpu,
                bytes.next_power_of_two(),
                vk::BufferUsageFlags::STORAGE_BUFFER,
                true,
            )?;
            let old = std::mem::replace(&mut self.csrc, b);
            old.destroy(&self.device);
            self.write(12, self.csrc.buffer, self.csrc.size);
        }
        self.refresh_clone(table);
        Ok(())
    }

    /// The clone table written again (the source's slots as they are now; it was made big
    /// enough by [`Dabs::set_clone`]).
    pub(crate) fn refresh_clone(&mut self, table: Option<(u32, u32, &[u32])>) {
        // SAFETY: the buffer holds the header and, with a table, every slot (set_clone); the
        // set isn't in use (every submission is waited for)
        unsafe {
            let w = self.csrc.ptr as *mut u32;
            match table {
                Some((tx, ty, slots)) if (4 + slots.len()) as u64 * 4 <= self.csrc.size => {
                    *w = tx;
                    *w.add(1) = ty;
                    *w.add(2) = 1;
                    *w.add(3) = 0;
                    std::ptr::copy_nonoverlapping(slots.as_ptr(), w.add(4), slots.len());
                }
                _ => {
                    std::ptr::write_bytes(w as *mut u8, 0, 16);
                }
            }
        }
    }

    /// Whether dabs held inside something are painted whole, and held in later by `lay`'s
    /// HOLD jobs (a feathered selection's stroke, held in as the brush engine holds it), or
    /// held in as each lands. Not while dabs wait to be painted.
    pub(crate) fn set_hold_later(&mut self, gpu: &Gpu, on: bool) -> Result<()> {
        if on == self.hold_later {
            return Ok(());
        }
        if !self.pending.is_empty() {
            return Err(Error::Missing("the GPU (dabs held in otherwise waiting)"));
        }
        gpu.settle()?;
        self.hold_later = on;
        if self.clip_mark.is_some() {
            // SAFETY: the clip's header is there (a clip is set); not in use (settled)
            unsafe { *(self.clip.ptr as *mut u32).add(3) = on as u32 };
        }
        Ok(())
    }

    /// The mark of what dabs are held inside now (None: nothing).
    pub(crate) fn clip_mark(&self) -> Option<u64> {
        self.clip_mark
    }

    /// Whether smudging dabs can be painted here.
    pub(crate) fn smudges(&self) -> bool {
        self.smudge.is_some()
    }

    /// Whether `numbers` still name the pictures they did (none was dropped meanwhile).
    pub(crate) fn picture_is(&self, n: u32, id: u64) -> bool {
        self.pictures.get(n as usize).is_some_and(|p| p.0 == id)
    }

    /// The buffers made big enough for what's pending (before it's recorded, which can't
    /// make buffers).
    pub(crate) fn reserve(&mut self, gpu: &Gpu, ntiles: usize) -> Result<()> {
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
            (p.smudge.len().max(1) * SMUDGE_WORDS * 4) as u64,
            (p.samples.len().max(1) * 16) as u64,
            (PENS * 8 * 4) as u64,
            (6 + ntiles) as u64 * 4,
            {
                let reads = p.smudge.iter().map(read_tiles).max().unwrap_or(0);
                ((WIDE_SUMS + reads * 5) * 4) as u64
            },
        ];
        // (a blend stroke's jobs)
        let lay_bytes = ((4 + p.lays.len() * 4) * 4) as u64;
        if self.lays.size < lay_bytes {
            let b = Buf::new(
                gpu,
                lay_bytes.next_power_of_two(),
                vk::BufferUsageFlags::STORAGE_BUFFER,
                true,
            )?;
            gpu.settle()?;
            let old = std::mem::replace(&mut self.lays, b);
            old.destroy(&self.device);
            self.write(14, self.lays.buffer, self.lays.size);
        }
        // (the biggest Deform step's area and margin)
        let warp = p
            .smudge
            .iter()
            .filter(|w| w[0] & S_WARP != 0)
            .map(|w| {
                let r = f32::from_bits(w[4]);
                let side = 2 * (r.ceil() as u64 + 1 + w[10] as u64) + 2;
                side * side * 16
            })
            .max()
            .unwrap_or(0);
        if self.scratch.size < warp {
            let b = Buf::new(
                gpu,
                warp.next_power_of_two(),
                vk::BufferUsageFlags::STORAGE_BUFFER,
                false,
            )?;
            gpu.settle()?;
            let old = std::mem::replace(&mut self.scratch, b);
            old.destroy(&self.device);
            self.write(13, self.scratch.buffer, self.scratch.size);
        }
        for (k, bytes) in sizes.into_iter().enumerate() {
            if self.bufs[k].size < bytes {
                let usage = if k == 9 {
                    vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_DST
                } else {
                    vk::BufferUsageFlags::STORAGE_BUFFER
                };
                let b = Buf::new(gpu, bytes.next_power_of_two(), usage, true)?;
                gpu.settle()?;
                let old = std::mem::replace(&mut self.bufs[k], b);
                old.destroy(&self.device);
                self.bind(k);
                if k == 9 {
                    // (the wide passes' sums start at nothing)
                    unsafe {
                        std::ptr::write_bytes(
                            self.bufs[9].ptr as *mut u8,
                            0,
                            self.bufs[9].size as usize,
                        )
                    };
                }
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
        seq_slots: Option<SeqSlots<'_>>,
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
            std::ptr::copy_nonoverlapping(
                p.smudge.as_ptr() as *const u32,
                self.bufs[5].ptr as *mut u32,
                p.smudge.len() * SMUDGE_WORDS,
            );
            std::ptr::copy_nonoverlapping(
                p.samples.as_ptr() as *const u32,
                self.bufs[6].ptr as *mut u32,
                p.samples.len() * 4,
            );
        }
        // the smudge pass: every dab in order, on the source's tiles
        let seq = match (p.seq, seq_slots) {
            (Some(_), Some((slots, tx, ty, origin))) => {
                // SAFETY: made big enough by `reserve` (6 words and every tile)
                unsafe {
                    let w = self.bufs[8].ptr as *mut u32;
                    *w = p.dabs.len() as u32;
                    *w.add(1) = 0;
                    *w.add(2) = tx;
                    *w.add(3) = ty;
                    *w.add(4) = origin.0 as u32;
                    *w.add(5) = origin.1 as u32;
                    std::ptr::copy_nonoverlapping(slots.as_ptr(), w.add(6), slots.len());
                }
                true
            }
            _ => false,
        };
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
        // (`KRAYUMI_GPU_NO_WIDE`: the `smudge` pass whatever the size, to compare against)
        // (smear dabs and Deform steps too, #961: a smear's colour picked as the pass does,
        // a Deform step's copy and its moved paint each over the whole GPU)
        let wide = seq
            && std::env::var_os("KRAYUMI_GPU_NO_WIDE").is_none()
            && p.dabs.iter().any(|w| wide_dab(w, &p.smudge));
        if wide {
            unsafe { self.record_wide(d, cmd, &p) };
        } else if let (true, Some(smudge)) = (seq, self.smudge) {
            unsafe {
                d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, smudge);
                d.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::COMPUTE,
                    self.layout,
                    0,
                    &[self.set],
                    &[],
                );
                d.cmd_dispatch(cmd, 1, 1, 1);
            }
        } else if !p.tiles.is_empty() {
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
        // a blend stroke: its buffer laid over the layer as it was, where it reached
        if !p.lays.is_empty() {
            // SAFETY: made big enough by `reserve` (the head and every job)
            unsafe {
                let w = self.lays.ptr as *mut u32;
                *w = p.lays.len() as u32;
                *w.add(1) = p.lay_head[0];
                *w.add(2) = p.lay_head[1];
                *w.add(3) = p.lay_head[2];
                std::ptr::copy_nonoverlapping(
                    p.lays.as_ptr() as *const u32,
                    w.add(4),
                    p.lays.len() * 4,
                );
                d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.lay);
                d.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::COMPUTE,
                    self.layout,
                    0,
                    &[self.set],
                    &[],
                );
                d.cmd_dispatch(cmd, p.lays.len() as u32 * 16, 1, 1);
            }
            barrier(
                vk::AccessFlags::SHADER_WRITE,
                vk::AccessFlags::SHADER_READ
                    | vk::AccessFlags::SHADER_WRITE
                    | vk::AccessFlags::TRANSFER_READ,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::PipelineStageFlags::COMPUTE_SHADER | vk::PipelineStageFlags::TRANSFER,
            );
        }
        true
    }
}

impl Dabs {
    /// The smudging stroke's dabs painted one at a time over the whole GPU: each dab's read
    /// (a workgroup per tile under it), its colour (`wide_dab`), then its pixels.
    ///
    /// SAFETY: as [`Dabs::record`]; the buffers hold what's pending.
    unsafe fn record_wide(&self, d: &ash::Device, cmd: vk::CommandBuffer, p: &Pending) {
        let step = || unsafe {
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
        unsafe {
            d.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::COMPUTE,
                self.layout,
                0,
                &[self.set],
                &[],
            );
        }
        WIDE_DABS.with(|c| c.set(c.get() + p.dabs.len() as u64));
        for (k, w) in p.dabs.iter().enumerate() {
            // (a Deform step: its copy, then its moved paint, as the `smudge` pass's `warp`)
            if let Some((ns, np)) = warp_pixels(w, &p.smudge) {
                let words: [u32; 4] = [k as u32, 0, 0, 0];
                let bytes: Vec<u8> = words.iter().flat_map(|v| v.to_ne_bytes()).collect();
                unsafe {
                    d.cmd_pipeline_barrier(
                        cmd,
                        vk::PipelineStageFlags::COMPUTE_SHADER,
                        vk::PipelineStageFlags::TRANSFER,
                        vk::DependencyFlags::empty(),
                        &[vk::MemoryBarrier::default()
                            .src_access_mask(
                                vk::AccessFlags::SHADER_READ | vk::AccessFlags::SHADER_WRITE,
                            )
                            .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE)],
                        &[],
                        &[],
                    );
                    d.cmd_update_buffer(cmd, self.bufs[9].buffer, 8 * 4, &bytes);
                    d.cmd_pipeline_barrier(
                        cmd,
                        vk::PipelineStageFlags::TRANSFER,
                        vk::PipelineStageFlags::COMPUTE_SHADER,
                        vk::DependencyFlags::empty(),
                        &[vk::MemoryBarrier::default()
                            .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                            .dst_access_mask(
                                vk::AccessFlags::SHADER_READ | vk::AccessFlags::SHADER_WRITE,
                            )],
                        &[],
                        &[],
                    );
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.wide[3]);
                    d.cmd_dispatch(cmd, ns.div_ceil(256).max(1), 1, 1);
                    step();
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.wide[4]);
                    d.cmd_dispatch(cmd, np.div_ceil(256).max(1), 1, 1);
                    step();
                }
                continue;
            }
            let read = reads(w, &p.smudge);
            let (ntx, tx0, ty0, n) = read.unwrap_or((1, 0, 0, 0));
            let words: [u32; 4] = [k as u32, ntx, tx0 as u32, ty0 as u32];
            let bytes: Vec<u8> = words.iter().flat_map(|v| v.to_ne_bytes()).collect();
            unsafe {
                // (the last dab's passes are done reading which dab it was)
                d.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::COMPUTE_SHADER,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::DependencyFlags::empty(),
                    &[vk::MemoryBarrier::default()
                        .src_access_mask(
                            vk::AccessFlags::SHADER_READ | vk::AccessFlags::SHADER_WRITE,
                        )
                        .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE)],
                    &[],
                    &[],
                );
                d.cmd_update_buffer(cmd, self.bufs[9].buffer, 8 * 4, &bytes);
                d.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::PipelineStageFlags::COMPUTE_SHADER,
                    vk::DependencyFlags::empty(),
                    &[vk::MemoryBarrier::default()
                        .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                        .dst_access_mask(
                            vk::AccessFlags::SHADER_READ | vk::AccessFlags::SHADER_WRITE,
                        )],
                    &[],
                    &[],
                );
                if n > 0 {
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.wide[0]);
                    d.cmd_dispatch(cmd, n, 1, 1);
                    step();
                }
                d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.wide[1]);
                d.cmd_dispatch(cmd, 1, 1, 1);
                step();
                d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.wide[2]);
                d.cmd_dispatch(cmd, dab_pixels(w).div_ceil(256).max(1), 1, 1);
                step();
            }
        }
    }
}

/// A dab's box's pixels (the shader's `dab_pixels`).
fn dab_pixels(w: &[u32; DAB_WORDS]) -> u32 {
    let (x, y, r) = (
        f32::from_bits(w[0]),
        f32::from_bits(w[1]),
        f32::from_bits(w[2]),
    );
    let rf = r + 1.0;
    let wd = ((x + rf).floor() as i32 - (x - rf).floor() as i32 + 1).max(0) as u32;
    let ht = ((y + rf).floor() as i32 - (y - rf).floor() as i32 + 1).max(0) as u32;
    wd * ht
}

/// The tiles a smudging's read sweeps: across, the first's x and y, and how many (as the
/// shader's `legacy_read` loops them).
fn read_box(s: &[u32; SMUDGE_WORDS]) -> (u32, i32, i32, u32) {
    let (x, y, r) = (
        f32::from_bits(s[2]),
        f32::from_bits(s[3]),
        f32::from_bits(s[4]),
    );
    let rf = r + 1.0;
    let tx0 = ((x - rf).floor() as i32).div_euclid(64);
    let tx1 = ((x + rf).floor() as i32).div_euclid(64);
    let ty0 = ((y - rf).floor() as i32).div_euclid(64);
    let ty1 = ((y + rf).floor() as i32).div_euclid(64);
    let ntx = (tx1 - tx0 + 1).max(0) as u32;
    let nty = (ty1 - ty0 + 1).max(0) as u32;
    (ntx, tx0, ty0, ntx * nty)
}

/// A smudging's read tiles (none if it doesn't sweep the canvas: no read, or the pigment
/// sampler's listed pixels).
fn read_tiles(s: &[u32; SMUDGE_WORDS]) -> usize {
    let f = s[0];
    if f & (S_UPDATE | S_SAMPLE) != (S_UPDATE | S_SAMPLE) || f & S_PIGMENT != 0 {
        return 0;
    }
    read_box(s).3 as usize
}

/// Dab `w`'s read over the canvas, if it sweeps one (see [`read_tiles`]).
fn reads(w: &[u32; DAB_WORDS], smudge: &[[u32; SMUDGE_WORDS]]) -> Option<(u32, i32, i32, u32)> {
    if w[D_FLAGS] & F_SMUDGE == 0 {
        return None;
    }
    let s = smudge.get(w[D_SMUDGE] as usize)?;
    (read_tiles(s) > 0).then(|| read_box(s))
}

thread_local! {
    /// Dabs recorded through the wide passes on this thread (for tests: that a big dab
    /// went over the whole GPU).
    static WIDE_DABS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many dabs this thread has recorded through the wide passes (#961; for tests).
pub fn wide_dabs() -> u64 {
    WIDE_DABS.with(|c| c.get())
}

/// A Deform step's pixels: its copy's (the area and margin) and its area's, as the shader's
/// `warp_box` works them out (None: not a Deform step).
fn warp_pixels(w: &[u32; DAB_WORDS], smudge: &[[u32; SMUDGE_WORDS]]) -> Option<(u32, u32)> {
    if w[D_FLAGS] & F_WARP == 0 {
        return None;
    }
    let s = smudge.get(w[D_SMUDGE] as usize)?;
    let (cx, cy, r) = (
        f32::from_bits(s[2]),
        f32::from_bits(s[3]),
        f32::from_bits(s[4]),
    );
    let m = s[10] as i64;
    let (x0, y0) = ((cx - r).floor() as i64, (cy - r).floor() as i64);
    let (x1, y1) = ((cx + r).ceil() as i64, (cy + r).ceil() as i64);
    let (sw, sh) = (x1 - x0 + 1 + 2 * m, y1 - y0 + 1 + 2 * m);
    let area = (x1 - x0 + 1) * (y1 - y0 + 1);
    Some(((sw * sh).max(0) as u32, area.max(0) as u32))
}

/// Whether dab `w` is wide enough for the wide passes (its box, or its read; a Deform
/// step's area).
fn wide_dab(w: &[u32; DAB_WORDS], smudge: &[[u32; SMUDGE_WORDS]]) -> bool {
    if w[D_FLAGS] & F_WARP != 0 {
        return smudge
            .get(w[D_SMUDGE] as usize)
            .is_some_and(|s| 2.0 * f32::from_bits(s[4]) > WIDE_PX);
    }
    let r = f32::from_bits(w[2]);
    let read = (w[D_FLAGS] & F_SMUDGE != 0)
        .then(|| smudge.get(w[D_SMUDGE] as usize))
        .flatten()
        .map_or(0.0, |s| f32::from_bits(s[4]));
    2.0 * r.max(read) > WIDE_PX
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
            self.clip.destroy(d);
            self.csrc.destroy(d);
            self.scratch.destroy(d);
            d.destroy_descriptor_pool(self.pool, None);
            d.destroy_pipeline(self.pipeline, None);
            d.destroy_pipeline(self.lay, None);
            self.lays.destroy(d);
            if let Some(p) = self.smudge {
                d.destroy_pipeline(p, None);
            }
            for p in self.wide {
                d.destroy_pipeline(p, None);
            }
            d.destroy_pipeline_layout(self.layout, None);
            d.destroy_descriptor_set_layout(self.set_layout, None);
        }
    }
}

/// A mark of what a stroke is held inside (its size and bytes, hashed): the same mark, the
/// same bytes, so they needn't go up again.
fn clip_mark(w: u32, h: u32, px: &[u8]) -> u64 {
    // (FNV-1a over 8 bytes at a time: a 4K canvas's in a few milliseconds)
    let mut x: u64 = 0xcbf2_9ce4_8422_2325 ^ ((w as u64) << 32 | h as u64);
    let (chunks, rest) = px.as_chunks::<8>();
    for c in chunks {
        x ^= u64::from_le_bytes(*c);
        x = x.wrapping_mul(0x0000_0100_0000_01b3);
    }
    for &b in rest {
        x ^= b as u64;
        x = x.wrapping_mul(0x0000_0100_0000_01b3);
    }
    x
}

/// The tiles a dab can paint (as hokusai's `draw_dab_default` finds them): its centre and
/// radius from its words.
pub fn dab_tiles(w: &[u32; DAB_WORDS]) -> (i32, i32, i32, i32) {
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

/// The tiles dab `w` reaches, and what its smudging reads around it too (a smudge's read, a
/// smear's pick, a Deform step's area and margin): a box (x0, y0, x1, y1) of tiles. For a
/// window on an endless page that puts tiles up as a stroke reaches them (a sketchbook's,
/// #960): what it reads must be up as well as what it paints.
pub fn dab_reach(w: &[u32; DAB_WORDS], smudge: &[[u32; SMUDGE_WORDS]]) -> (i32, i32, i32, i32) {
    let own = dab_tiles(w);
    if w[D_FLAGS] & (F_SMUDGE | F_PICK | F_WARP) == 0 {
        return own;
    }
    let Some(sm) = smudge.get(w[D_SMUDGE] as usize) else {
        return own;
    };
    let (x, y) = (f32::from_bits(sm[2]), f32::from_bits(sm[3]));
    let warp = if sm[0] & S_WARP != 0 {
        sm[10] as f32
    } else {
        0.0
    };
    let r = f32::from_bits(sm[4]).max(0.0) + 1.0 + warp;
    if !(x.is_finite() && y.is_finite() && r.is_finite()) {
        return own;
    }
    let t = |v: f32| (v.floor() as i32).div_euclid(64);
    (
        own.0.min(t(x - r)),
        own.1.min(t(y - r)),
        own.2.max(t(x + r)),
        own.3.max(t(y + r)),
    )
}

/// Whether dabs need the one-at-a-time pass (they smudge, read the paint under them, or
/// move it).
pub(crate) fn needs_seq(dabs: &[[u32; DAB_WORDS]], smudge: &[[u32; SMUDGE_WORDS]]) -> bool {
    !smudge.is_empty() || dabs.iter().any(|w| w[D_FLAGS] & (F_PICK | F_WARP) != 0)
}
