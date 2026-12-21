//! Layers composited on the GPU: each drawing's tiles kept in GPU memory (an atlas of
//! 64 × 64 tiles, premultiplied linear fix15 as the brush engine paints them), and the
//! picture made from them in a compute shader (`shaders/layers.wgsl`) with the brush
//! engine's own arithmetic, so it matches the CPU's picture to within one level a channel.
//!
//! - **Sources:** anything with tiles (a drawing, a layer's mask) by an id the caller picks.
//!   Their tiles go up once ([`Compositor::put_tile`]) and stay until forgotten or put
//!   away for room (the least recently shown first), so going to another frame mostly
//!   points the shader at other tiles.
//! - **A frame:** the layers, bottom first, each a source with its opacity, blend mode,
//!   visibility, clipping and mask, and the onion skin's sources
//!   ([`Compositor::set_frame`]). Only tiles whose sources, settings or pixels changed are
//!   composited again.
//! - **The picture** goes into the [`Canvas`] the interface shows, with the next draw
//!   ([`crate::Renderer2d::draw_composited`]).

use std::collections::HashMap;
use std::ffi::c_void;

use ash::vk;

use super::{Ctx, Error, Gpu, Result};

const SPIRV: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/layers.spv"));

/// Tiles are this many pixels a side.
pub const TILE: u32 = 64;
/// One tile's bytes (8 a pixel).
pub const TILE_BYTES: u64 = (TILE * TILE * 8) as u64;
/// Most layers in a frame (on a canvas up to [`BIG_CANVAS_TILES`] tiles), and onion skin
/// entries.
pub const MAX_LAYERS: usize = 128;
pub const MAX_ONION: usize = 4;
/// A bigger canvas (more 64-pixel tiles than this: past about 5800 × 5800) keeps
/// [`BIG_CANVAS_LAYERS`]: each tile lists a slot for each layer, so the frame's
/// description grows with tiles × layers.
pub const BIG_CANVAS_TILES: usize = 8192;
pub const BIG_CANVAS_LAYERS: usize = 32;
const EMPTY: u32 = u32::MAX;
/// The frame description's parts (words; see `shaders/layers.wgsl`).
const LAYERS_AT: usize = 16;
const ONIONS_AT: usize = LAYERS_AT + 4 * MAX_LAYERS;
/// each onion entry's shift: x, y, and the turn's cosine and sine
const ONION_SHIFTS_AT: usize = ONIONS_AT + 4 * MAX_ONION;
const DIRTY_AT: usize = ONION_SHIFTS_AT + 4 * MAX_ONION;

/// The most layers the GPU composites on a canvas `width` × `height` (more: the painter
/// composites on the CPU).
pub fn max_layers_for(width: u32, height: u32) -> usize {
    let ntiles = (width.div_ceil(TILE) * height.div_ceil(TILE)) as usize;
    if ntiles > BIG_CANVAS_TILES {
        BIG_CANVAS_LAYERS
    } else {
        MAX_LAYERS
    }
}
/// The top bit of a source retired with a kept read to do ([`Compositor::retire`]).
const RETIRED: u64 = 1 << 63;
/// A tile to composite whose prefix (see [`Compositor::set_frame`]) is made again.
const REBUILD: u32 = 1 << 31;
/// Layers unchanged for this many frames in a row, from the bottom, are kept composited
/// (the prefix), when there are at least `PREFIX_MIN` of them.
const STABLE_FRAMES: u64 = 4;
const PREFIX_MIN: usize = 3;
/// Tiles uploaded in one go, at most (16 MB of staging).
const STAGING_TILES: usize = 512;

/// A pixel as the brush engine keeps it: premultiplied linear fix15 RGBA, 64 × 64 a tile.
pub type TilePx = [[[u16; 4]; 64]; 64];

/// Tiles read back from the GPU: each position, and its pixels (None: nothing there).
pub type TilesBack = Vec<((i32, i32), Option<Box<TilePx>>)>;

/// A read of a source's tiles asked for, done with the next frame
/// ([`Compositor::read_later`]).
struct ReadAsk {
    id: u64,
    tag: u64,
    keys: Vec<(i32, i32)>,
    /// kept: its source isn't let go before it's done ([`Compositor::read_later_kept`])
    keep: bool,
}

/// A read recorded into the frame being run: each tile held (its position, index and slot,
/// and where it goes in the read buffer), and the positions on the picture with nothing.
struct ReadGoing {
    id: u64,
    tag: u64,
    keep: bool,
    held: Vec<((i32, i32), usize, u32, u64)>,
    empty: Vec<(i32, i32)>,
}

/// One layer of a frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GpuLayer {
    /// its pixels (a source)
    pub source: u64,
    /// its mask (a source: white shows, black hides, unpainted shows)
    pub mask: Option<u64>,
    pub opacity: f32,
    /// the brush engine's [`Blend`] as a number (`Blend::index`, its place in `Blend::ALL`;
    /// the shader's `mix3` lists them)
    pub blend: u32,
    pub visible: bool,
    pub clip: bool,
    /// an adjustment layer: it has no pixels (its source is ignored); it changes the colours
    /// of everything below it through its mask and opacity, as [`GpuAdjust`] number this
    /// (an index into [`Compositor::set_adjusts`]' list)
    pub adjust: Option<u32>,
    /// a group with a blend mode of its own: 1, it starts here (the layers after it are put
    /// together onto transparency on their own); 2, it ends here, laid over what's below as
    /// one layer with this entry's opacity, blend and eye (not clipped, no mask). 0: a layer.
    /// (Its source is ignored. Groups nest up to [`MAX_GROUP_DEPTH`] deep.)
    pub group: u8,
}

/// How deep groups with a blend of their own may nest in a frame.
pub const MAX_GROUP_DEPTH: usize = 4;

/// An adjustment layer's change, as the brush engine's `adjust::colour_op` does it: hue
/// (degrees), saturation, brightness, contrast, a colour everything takes, curves / levels
/// (a 0–255 table a channel), a gradient map (256 colours, dark to light) and colour
/// balance (a table a channel, and whether the lightness is kept).
#[derive(Debug, Clone, PartialEq)]
pub struct GpuAdjust {
    pub hue: f32,
    pub saturation: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub recolour: Option<[f32; 3]>,
    pub tone: Option<[[u8; 256]; 3]>,
    pub map: Option<[[u8; 3]; 256]>,
    pub balance: Option<([[u8; 256]; 3], bool)>,
}

/// One adjustment's words in the frame's description (see `shaders/layers.wgsl`): the
/// numbers, its flags, the colour, then the tables packed four bytes a word (curves /
/// levels, the gradient map, colour balance); `layers.wgsl` steps by this many.
const ADJUST_WORDS: usize = 8 + 192 + 192 + 192;

impl GpuAdjust {
    fn write(&self, out: &mut [u32]) {
        out[0] = self.hue.to_bits();
        out[1] = self.saturation.to_bits();
        out[2] = self.brightness.to_bits();
        out[3] = self.contrast.to_bits();
        out[4] = self.recolour.is_some() as u32
            | (self.tone.is_some() as u32) << 1
            | (self.map.is_some() as u32) << 2
            | (self.balance.is_some() as u32) << 3
            | (self.balance.is_some_and(|b| b.1) as u32) << 4;
        let rc = self.recolour.unwrap_or_default();
        for k in 0..3 {
            out[5 + k] = rc[k].to_bits();
        }
        let mut pack = |at: usize, bytes: &mut dyn Iterator<Item = u8>| {
            for (i, b) in bytes.enumerate() {
                let w = &mut out[at + i / 4];
                if i % 4 == 0 {
                    *w = 0;
                }
                *w |= (b as u32) << ((i % 4) * 8);
            }
        };
        if let Some(t) = &self.tone {
            pack(8, &mut t.iter().flatten().copied());
        }
        if let Some(m) = &self.map {
            pack(8 + 192, &mut m.iter().flatten().copied());
        }
        if let Some((b, _)) = &self.balance {
            pack(8 + 384, &mut b.iter().flatten().copied());
        }
    }
}

/// One onion skin entry: a source's lines tinted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OnionLayer {
    pub source: u64,
    /// sRGB 0–1 (negative: the drawing's own colours)
    pub tint: [f32; 3],
    /// 0–255
    pub opacity: u32,
    /// shift & trace: moved by (x, y) canvas px and turned by degrees about the canvas's
    /// middle (only how it shows)
    pub shift: [f32; 3],
}

impl OnionLayer {
    fn shifted(&self) -> bool {
        self.shift != [0.0; 3]
    }
}

/// A source's tiles: the slot each tile position is in (or none), and what's in it.
struct Source {
    slots: Vec<u32>,
    hashes: Vec<u64>,
    count: u32,
    /// the frame it was last wanted in
    used: u64,
}

/// The layers on the GPU, composited into a picture.
pub struct Compositor {
    device: ash::Device,
    pub width: u32,
    pub height: u32,
    tiles_x: u32,
    ntiles: usize,
    /// the tile its first tile is (tiles are placed from there: a painting-only
    /// compositor's window on an endless page, [`Compositor::set_origin`])
    origin: (i32, i32),
    /// only paints (strokes' dabs into tiles read back): it never composites a picture
    painting_only: bool,
    /// the source clone dabs copy from ([`Compositor::set_clone_source`])
    clone_src: Option<u64>,
    /// tiles copied slot to slot with the next uploads (from, to): [`Compositor::snapshot`]
    copies: Vec<(u32, u32)>,
    /// the style passes (made the first time a style is)
    styler: Option<super::style::Styler>,
    set_layout: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    pool: vk::DescriptorPool,
    set: vk::DescriptorSet,
    atlas: Buf,
    /// slots the atlas holds, and the most it may grow to
    capacity: u32,
    max_slots: u32,
    /// growing ran out of the GPU's memory ([`Compositor::memory_short`])
    memory_short: bool,
    /// bottom layers' sources moved off the GPU while the prefix holds them
    /// ([`Compositor::park_bottom`]), and those wanted back ([`Compositor::take_unpark`])
    parked: std::collections::HashSet<u64>,
    unpark: std::collections::HashSet<u64>,
    free: Vec<u32>,
    top: u32,
    sources: HashMap<u64, Source>,
    stamp: u64,
    staging: Buf,
    /// what the staging buffer holds: the slot each of its tiles goes to (and where each
    /// slot's is, so a slot is written once a go)
    staged: Vec<u32>,
    staged_at: HashMap<u32, usize>,
    frame: Buf,
    frame_words: usize,
    lut: Buf,
    pub(crate) out: Buf,
    /// the frame's layers and onion skin, and the slots each tile showed with
    layers: Vec<GpuLayer>,
    onion: Vec<OnionLayer>,
    /// the adjustment layers' changes ([`Compositor::set_adjusts`])
    adjusts: Vec<GpuAdjust>,
    /// the sources this frame shows (a change to another's tiles needs no compositing)
    in_frame: std::collections::HashSet<u64>,
    shown: Vec<u32>,
    dirty: Vec<bool>,
    any_dirty: bool,
    /// tiles composited, waiting to go into the canvas (tile indices)
    pub(crate) done: Vec<u32>,
    /// for stats: tiles uploaded so far
    pub uploads: u64,
    /// for checks: reads waited for ([`Compositor::read_tiles`]) so far
    pub reads_waited: u64,
    /// the bottom layers that haven't changed lately, kept composited (each pixel's colour
    /// and the alpha clipped layers show through, as the shader has them after those
    /// layers): how many, where it's up to date, and since when each layer is unchanged
    prefix: Buf,
    prefix_k: usize,
    prefix_ok: Vec<bool>,
    /// the pixels are Display P3: shown converted to sRGB ([`Compositor::set_p3_display`])
    p3_display: bool,
    /// the most layers this canvas composites ([`max_layers_for`]): each tile's table has a
    /// row for each
    max_layers: usize,
    changed_at: [u64; MAX_LAYERS],
    /// the layer rows the last frame filled (rows past both this and the frame's layers
    /// are empty already, and aren't looked at again)
    rows_used: usize,
    frames: u64,
    /// sources whose tiles changed since the last frame
    touched: std::collections::HashSet<u64>,
    /// brush dabs painted into the tiles (made when first wanted)
    dabs: Option<super::dabs::Dabs>,
    /// tiles read back come here (cached memory, kept for the next)
    back: Option<Buf>,
    /// tile reads asked for, done with the next frame ([`Compositor::read_later`])
    asks: Vec<ReadAsk>,
    /// the reads in the frame being run
    going: Vec<ReadGoing>,
    /// reads done, waiting to be taken: their tag, their source, their tiles
    ready: Vec<(u64, u64, TilesBack)>,
    /// the next id a source put away with a kept read to do takes ([`Compositor::forget`])
    retire_seq: u64,
    /// where reads done with a frame come (cached memory, kept for the next)
    later: Option<Buf>,
    /// the frame the GPU may still be drawing (reads it took are done when it is)
    sync: std::sync::Arc<super::FrameSync>,
}

/// A buffer and its memory (mapped when host-visible).
pub(crate) struct Buf {
    pub(crate) buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    pub(crate) ptr: *mut c_void,
    pub(crate) size: u64,
    coherent: bool,
}

impl Buf {
    pub(crate) fn new(
        gpu: &Gpu,
        size: u64,
        usage: vk::BufferUsageFlags,
        host: bool,
    ) -> Result<Buf> {
        let want = if host {
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT
        } else {
            vk::MemoryPropertyFlags::DEVICE_LOCAL
        };
        Self::with(gpu, size, usage, &[want])
    }

    /// A buffer the CPU reads what the GPU wrote from: cached memory where there is some
    /// (reading uncached memory is many times slower), coherent where it can be.
    pub(crate) fn for_reading(gpu: &Gpu, size: u64) -> Result<Buf> {
        use vk::MemoryPropertyFlags as M;
        Self::with(
            gpu,
            size,
            vk::BufferUsageFlags::TRANSFER_DST,
            &[
                M::HOST_VISIBLE | M::HOST_CACHED | M::HOST_COHERENT,
                M::HOST_VISIBLE | M::HOST_CACHED,
                M::HOST_VISIBLE | M::HOST_COHERENT,
            ],
        )
    }

    /// What the GPU wrote, seen by the CPU (for memory that isn't coherent).
    pub(crate) fn invalidate(&self, d: &ash::Device) {
        if !self.coherent && !self.ptr.is_null() {
            // SAFETY: the whole of this mapped memory
            let _ = unsafe {
                d.invalidate_mapped_memory_ranges(&[vk::MappedMemoryRange::default()
                    .memory(self.memory)
                    .offset(0)
                    .size(vk::WHOLE_SIZE)])
            };
        }
    }

    /// A buffer in the first of `wants` the GPU has (mapped when it's host-visible).
    pub(crate) fn with(
        gpu: &Gpu,
        size: u64,
        usage: vk::BufferUsageFlags,
        wants: &[vk::MemoryPropertyFlags],
    ) -> Result<Buf> {
        let d = &gpu.device;
        unsafe {
            let buffer = d
                .create_buffer(
                    &vk::BufferCreateInfo::default().size(size).usage(usage),
                    None,
                )
                .ctx("vkCreateBuffer")?;
            let req = d.get_buffer_memory_requirements(buffer);
            let Some((ty, want)) = wants
                .iter()
                .find_map(|&w| gpu.memory_type(req.memory_type_bits, w).map(|t| (t, w)))
            else {
                d.destroy_buffer(buffer, None);
                return Err(Error::Missing("memory for the GPU layers"));
            };
            let host = want.contains(vk::MemoryPropertyFlags::HOST_VISIBLE);
            let coherent = want.contains(vk::MemoryPropertyFlags::HOST_COHERENT);
            let memory = match d.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(ty),
                None,
            ) {
                Ok(m) => m,
                Err(e) => {
                    d.destroy_buffer(buffer, None);
                    return Err(Error::Vk("vkAllocateMemory", e));
                }
            };
            d.bind_buffer_memory(buffer, memory, 0)
                .ctx("vkBindBufferMemory")?;
            let ptr = if host {
                d.map_memory(memory, 0, size, vk::MemoryMapFlags::empty())
                    .ctx("vkMapMemory")?
            } else {
                std::ptr::null_mut()
            };
            Ok(Buf {
                buffer,
                memory,
                ptr,
                size,
                coherent,
            })
        }
    }

    pub(crate) fn destroy(&self, d: &ash::Device) {
        // SAFETY: made by this device; the caller waited for the GPU
        unsafe {
            if !self.ptr.is_null() {
                d.unmap_memory(self.memory);
            }
            d.destroy_buffer(self.buffer, None);
            d.free_memory(self.memory, None);
        }
    }
}

/// A quick hash of a tile's pixels (to tell whether a tile that may have changed did).
pub fn tile_hash(px: &TilePx) -> u64 {
    // SAFETY: a tile is 32 768 bytes of u16s: 4096 u64s, aligned (u16 alignment is
    // enough for an unaligned read, done as such)
    let words =
        unsafe { std::slice::from_raw_parts(px.as_ptr() as *const u8, TILE_BYTES as usize) };
    let mut h = [
        0x9E37_79B9_7F4A_7C15u64,
        0xC2B2_AE3D_27D4_EB4F,
        0x1656_67B1_9E37_79F9,
        0x27D4_EB2F_1656_67C5,
    ];
    for c in words.as_chunks::<32>().0 {
        for (k, lane) in h.iter_mut().enumerate() {
            let v = u64::from_le_bytes(c.as_chunks::<8>().0[k]);
            *lane = (*lane ^ v)
                .wrapping_mul(0x0000_0100_0000_01B3)
                .rotate_left(29);
        }
    }
    h.iter().fold(0xCBF2_9CE4_8422_2325, |a, &l| {
        (a ^ l).wrapping_mul(0x9E37_79B9_7F4A_7C15)
    }) | 1
}

/// Whether nothing is painted in a tile.
fn blank(px: &TilePx) -> bool {
    px.iter().flatten().all(|p| p[3] == 0)
}

impl Compositor {
    /// A compositor for a `width` × `height` picture. `lut` is the brush engine's table from
    /// linear fix15 (0..=32768) to sRGB 0–1. `budget` caps all the GPU memory it takes (bytes):
    /// the tiles get what the picture, the kept bottom layers and the uploads leave.
    pub fn new(gpu: &Gpu, width: u32, height: u32, lut: &[f32], budget: u64) -> Result<Compositor> {
        Self::make(gpu, width, height, lut, budget, false)
    }

    /// A compositor that only paints: strokes' dabs go into a `width` × `height` window of
    /// tiles, placed anywhere with [`Compositor::set_origin`] (an endless page's), and are
    /// read back ([`Compositor::read_tiles`]); it makes no picture (no room for one taken),
    /// and its tiles start few and grow as they're wanted. Smudging dabs aren't painted
    /// here.
    pub fn painting_only(
        gpu: &Gpu,
        width: u32,
        height: u32,
        lut: &[f32],
        budget: u64,
    ) -> Result<Compositor> {
        Self::make(gpu, width, height, lut, budget, true)
    }

    fn make(
        gpu: &Gpu,
        width: u32,
        height: u32,
        lut: &[f32],
        budget: u64,
        painting_only: bool,
    ) -> Result<Compositor> {
        if lut.len() != 32769 {
            return Err(Error::Missing("the colour table"));
        }
        let d = &gpu.device;
        let tiles_x = width.div_ceil(TILE);
        let ntiles = (tiles_x * height.div_ceil(TILE)) as usize;
        let max_range = unsafe { gpu.instance.get_physical_device_properties(gpu.physical) }
            .limits
            .max_storage_buffer_range as u64;
        // (at most three quarters of what the GPU has left for the app now: the driver's
        // figure where it gives one, after everything else on the machine; else half its
        // memory)
        let (allowed, used) = gpu.memory_budget();
        let room = if used > 0 {
            allowed.saturating_sub(used) / 4 * 3
        } else {
            allowed / 2
        };
        let room = if room == 0 { budget } else { room };
        let picture = if painting_only {
            0
        } else {
            width as u64 * height as u64 * 4
        };
        let ml = if painting_only {
            1
        } else {
            max_layers_for(width, height)
        };
        // the picture, the kept bottom layers (16 bytes a pixel), the staging buffer, the
        // frame's description and the colour table
        let fixed = picture * 5
            + STAGING_TILES as u64 * TILE_BYTES
            + (DIRTY_AT + ntiles * (1 + 2 * ml + MAX_ONION) + ml * ADJUST_WORDS) as u64 * 4
            + 32769 * 4;
        let max_slots = (budget.min(room).saturating_sub(fixed).min(max_range) / TILE_BYTES)
            .max(ntiles as u64) as u32;
        let capacity = if painting_only {
            256.min(max_slots)
        } else {
            (2 * ntiles as u32).clamp(256, max_slots)
        };
        let frame_words = if painting_only {
            DIRTY_AT + ml * ADJUST_WORDS
        } else {
            DIRTY_AT + ntiles * (1 + 2 * ml + MAX_ONION) + ml * ADJUST_WORDS
        };
        let storage = vk::BufferUsageFlags::STORAGE_BUFFER;
        let atlas = Buf::new(
            gpu,
            capacity as u64 * TILE_BYTES,
            storage | vk::BufferUsageFlags::TRANSFER_DST | vk::BufferUsageFlags::TRANSFER_SRC,
            false,
        )?;
        let staging = Buf::new(
            gpu,
            STAGING_TILES as u64 * TILE_BYTES,
            vk::BufferUsageFlags::TRANSFER_SRC,
            true,
        )?;
        let frame = Buf::new(gpu, frame_words as u64 * 4, storage, true)?;
        let lut_buf = Buf::new(gpu, lut.len() as u64 * 4, storage, true)?;
        // SAFETY: the mapped table is as big as `lut`
        unsafe {
            std::ptr::copy_nonoverlapping(lut.as_ptr(), lut_buf.ptr as *mut f32, lut.len());
        }
        let out = Buf::new(
            gpu,
            picture.max(16),
            storage | vk::BufferUsageFlags::TRANSFER_SRC,
            false,
        )?;
        unsafe {
            let words = ash::util::read_spv(&mut std::io::Cursor::new(SPIRV))
                .map_err(|_| Error::Missing("the layers shader"))?;
            let module = d
                .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)
                .ctx("vkCreateShaderModule")?;
            let bindings: Vec<_> = (0..5)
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
                    gpu.pipeline_cache,
                    &[vk::ComputePipelineCreateInfo::default()
                        .stage(stage)
                        .layout(layout)],
                    None,
                )
                .map_err(|(_, e)| Error::Vk("vkCreateComputePipelines", e))?[0];
            d.destroy_shader_module(module, None);
            let sizes = [vk::DescriptorPoolSize {
                ty: vk::DescriptorType::STORAGE_BUFFER,
                descriptor_count: 5,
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
            let c = Compositor {
                device: d.clone(),
                width,
                height,
                tiles_x,
                ntiles,
                origin: (0, 0),
                painting_only,
                clone_src: None,
                copies: Vec::new(),
                styler: None,
                set_layout,
                layout,
                pipeline,
                pool,
                set,
                atlas,
                capacity,
                max_slots,
                memory_short: false,
                parked: Default::default(),
                unpark: Default::default(),
                free: Vec::new(),
                top: 0,
                sources: HashMap::new(),
                stamp: 1,
                staging,
                staged: Vec::new(),
                staged_at: HashMap::new(),
                frame,
                frame_words,
                lut: lut_buf,
                out,
                layers: Vec::new(),
                onion: Vec::new(),
                adjusts: Vec::new(),
                in_frame: Default::default(),
                shown: if painting_only {
                    Vec::new()
                } else {
                    vec![EMPTY - 1; ntiles * (2 * ml + MAX_ONION)]
                },
                dirty: vec![true; ntiles],
                any_dirty: true,
                done: Vec::new(),
                uploads: 0,
                reads_waited: 0,
                prefix: Buf::new(gpu, 16, storage, false)?,
                prefix_k: 0,
                prefix_ok: vec![false; ntiles],
                p3_display: false,
                max_layers: ml,
                changed_at: [0; MAX_LAYERS],
                rows_used: ml,
                frames: 0,
                touched: Default::default(),
                dabs: None,
                back: None,
                asks: Vec::new(),
                going: Vec::new(),
                ready: Vec::new(),
                retire_seq: 0,
                later: None,
                sync: gpu.sync.clone(),
            };
            for b in 0..5 {
                c.bind(b);
            }
            Ok(c)
        }
    }

    fn bind(&self, binding: u32) {
        let buf = match binding {
            0 => &self.atlas,
            1 => &self.frame,
            2 => &self.lut,
            3 => &self.out,
            _ => &self.prefix,
        };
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

    /// GPU memory this holds (bytes): the tiles, the picture, the frame's description.
    pub fn gpu_bytes(&self) -> u64 {
        self.atlas.size
            + self.out.size
            + self.frame.size
            + self.lut.size
            + self.staging.size
            + self.prefix.size
    }

    /// Tiles held now.
    pub fn tiles_held(&self) -> u32 {
        self.top - self.free.len() as u32
    }

    /// Whether the GPU ran out of memory growing the layers' tiles (they're kept to what they
    /// have since): a budget to start lower next time ([`Compositor::tiles_bytes`]).
    pub fn memory_short(&self) -> bool {
        self.memory_short
    }

    /// The memory the layers' tiles take now, bytes.
    pub fn tiles_bytes(&self) -> u64 {
        self.capacity as u64 * TILE_BYTES
    }

    /// Bottom layers kept composited now (the prefix: see [`Compositor::set_frame`]).
    pub fn prefix_layers(&self) -> usize {
        self.prefix_k
    }

    /// Sources held now.
    pub fn sources_held(&self) -> usize {
        self.sources.len()
    }

    /// A new frame begins: what it wants is marked as it's asked for ([`Compositor::has`],
    /// [`Compositor::put_tile`]), and only sources not wanted in it make room for others.
    pub fn begin_frame(&mut self) {
        self.stamp += 1;
    }

    /// Whether a source is here (all its tiles); it's wanted in this frame.
    pub fn has(&mut self, id: u64) -> bool {
        let stamp = self.stamp;
        self.sources.get_mut(&id).map(|s| s.used = stamp).is_some()
    }

    /// Whether `tiles` more fit without putting anything away (with a picture's worth of
    /// tiles left over, for what a frame changes).
    pub fn room(&self, tiles: usize) -> bool {
        self.tiles_held() as u64 + tiles as u64 + self.ntiles as u64 <= self.max_slots as u64
    }

    /// Room for `tiles` more and some to spare, made now (the atlas grown, if it may): for
    /// work between frames, so a frame that shows new drawings doesn't wait for it.
    pub fn reserve(&mut self, gpu: &Gpu, tiles: usize) -> Result<()> {
        let spare = (tiles + 2048) as u64;
        let free = (self.capacity - self.top) as u64 + self.free.len() as u64;
        if free < spare && self.capacity < self.max_slots {
            let want = self.capacity as u64 + spare - free;
            let to = want
                .max(self.capacity as u64 + (self.capacity / 4) as u64)
                .min(self.max_slots as u64) as u32;
            self.grow(gpu, to)?;
        }
        Ok(())
    }

    /// Whether a source is here (without counting it as wanted in this frame).
    pub fn holds(&self, id: u64) -> bool {
        self.sources.contains_key(&id)
    }

    /// A source with no tiles yet (its tiles follow with [`Compositor::put_tile`]).
    pub fn start(&mut self, id: u64) {
        let (stamp, n) = (self.stamp, self.ntiles);
        if let Some(s) = self.sources.get_mut(&id) {
            s.used = stamp;
            return;
        }
        self.sources.insert(
            id,
            Source {
                slots: vec![EMPTY; n],
                hashes: vec![0; n],
                count: 0,
                used: stamp,
            },
        );
    }

    /// The hash of a source's tile as it was put (None: not here, or blank).
    pub fn tile_hash_of(&self, id: u64, key: (i32, i32)) -> Option<u64> {
        let t = self.index(key)?;
        let s = self.sources.get(&id)?;
        (s.slots[t] != EMPTY).then_some(s.hashes[t])
    }

    /// Where this compositor's tiles are: the tile its first one is (a painting-only one's
    /// window on an endless page). Moved, every source is let go (they were placed the old
    /// way). Not while dabs wait to be painted (Err).
    pub fn set_origin(&mut self, origin: (i32, i32)) -> Result<()> {
        if origin == self.origin {
            return Ok(());
        }
        if self.dabs.as_ref().is_some_and(|d| !d.pending.is_empty()) {
            return Err(Error::Missing("the GPU (dabs waiting)"));
        }
        self.forget_all();
        self.origin = origin;
        Ok(())
    }

    /// The tile this compositor's first tile is (see [`Compositor::set_origin`]).
    pub fn origin(&self) -> (i32, i32) {
        self.origin
    }

    /// Whether tile `key` is one this compositor has room for (in its window).
    pub fn places(&self, key: (i32, i32)) -> bool {
        self.index(key).is_some()
    }

    fn index(&self, (tx, ty): (i32, i32)) -> Option<usize> {
        let (tx, ty) = (tx - self.origin.0, ty - self.origin.1);
        let th = self.ntiles as u32 / self.tiles_x;
        (tx >= 0 && ty >= 0 && (tx as u32) < self.tiles_x && (ty as u32) < th)
            .then(|| ty as usize * self.tiles_x as usize + tx as usize)
    }

    /// A source's tile at `key` (None or blank: nothing there). Tiles off the picture are
    /// left out; a tile as it already is isn't uploaded again. Returns whether it changed;
    /// an error when there's no room even with every source not wanted now put away.
    pub fn put_tile(
        &mut self,
        gpu: &Gpu,
        id: u64,
        key: (i32, i32),
        px: Option<&TilePx>,
    ) -> Result<bool> {
        // (moved off the GPU: changed, so wanted back whole, from the painter; this tile with
        // the rest then)
        if self.parked.contains(&id) {
            self.unpark.insert(id);
            return Ok(false);
        }
        // (the last frame may still be copying from the staging buffer)
        gpu.settle()?;
        self.start(id);
        let Some(t) = self.index(key) else {
            return Ok(false);
        };
        let px = px.filter(|p| !blank(p));
        let had = self.sources[&id].slots[t];
        let Some(px) = px else {
            if had == EMPTY {
                return Ok(false);
            }
            let s = self
                .sources
                .get_mut(&id)
                .ok_or(Error::Missing("the drawing on the GPU"))?;
            s.slots[t] = EMPTY;
            s.count -= 1;
            self.free.push(had);
            if self.in_frame.contains(&id) {
                self.mark(t);
                self.touched.insert(id);
            }
            return Ok(true);
        };
        let h = tile_hash(px);
        if had != EMPTY && self.sources[&id].hashes[t] == h {
            return Ok(false);
        }
        let slot = if had != EMPTY {
            had
        } else {
            let slot = self.slot(gpu)?;
            let s = self
                .sources
                .get_mut(&id)
                .ok_or(Error::Missing("the drawing on the GPU"))?;
            s.slots[t] = slot;
            s.count += 1;
            slot
        };
        self.sources
            .get_mut(&id)
            .ok_or(Error::Missing("the drawing on the GPU"))?
            .hashes[t] = h;
        let i = match self.staged_at.get(&slot) {
            Some(&i) => i,
            None => {
                if self.staged.len() == STAGING_TILES {
                    self.upload_now(gpu)?;
                }
                self.staged.push(slot);
                self.staged_at.insert(slot, self.staged.len() - 1);
                self.staged.len() - 1
            }
        };
        let at = i as u64 * TILE_BYTES;
        // SAFETY: inside the mapped staging buffer (STAGING_TILES tiles)
        unsafe {
            std::ptr::copy_nonoverlapping(
                px.as_ptr() as *const u8,
                (self.staging.ptr as *mut u8).add(at as usize),
                TILE_BYTES as usize,
            );
        }
        self.uploads += 1;
        if self.in_frame.contains(&id) {
            self.mark(t);
            self.touched.insert(id);
        }
        Ok(true)
    }

    /// Tile `t` is composited again, its prefix too.
    fn mark(&mut self, t: usize) {
        self.dirty[t] = true;
        self.prefix_ok[t] = false;
        self.any_dirty = true;
    }

    /// Whether the GPU's tiles are getting full (three quarters of what they may take):
    /// time to move the bottom layers off ([`Compositor::park_bottom`]).
    pub fn tight(&self) -> bool {
        self.tiles_held() as u64 * 4 >= self.max_slots as u64 * 3
    }

    /// The bottom layers the prefix holds composited moved off the GPU (#964): their tiles
    /// let go, the frame going on from the prefix without them, so a big project fits a
    /// small GPU. Only when the prefix is whole and nothing is waiting; not a source also
    /// shown above it (the same drawing on another layer, the onion skin). Anything that
    /// would want their pixels again (a change to them or under the prefix, the layers
    /// otherwise, a stroke) asks for them back ([`Compositor::take_unpark`]), and that tile
    /// waits a frame meanwhile. How many tiles were let go.
    pub fn park_bottom(&mut self, allowed: &dyn Fn(u64) -> bool) -> usize {
        let k = self.prefix_k;
        let busy = self.dabs.as_ref().is_some_and(|d| !d.pending.is_empty())
            || !self.staged.is_empty()
            || !self.asks.is_empty()
            || !self.going.is_empty();
        if k == 0 || busy || self.any_dirty {
            return 0;
        }
        // (the prefix made only where tiles were composited since: the rest made now, with
        // the next frame, and the layers moved off on a quiet one after)
        if !self.prefix_ok.iter().all(|&ok| ok) {
            for t in 0..self.ntiles {
                if !self.prefix_ok[t] {
                    self.dirty[t] = true;
                    self.any_dirty = true;
                }
            }
            return 0;
        }
        let n = self.ntiles;
        let ml = self.max_layers;
        let mut freed = 0;
        for l in 0..k.min(self.layers.len()) {
            let lay = self.layers[l];
            for (id, row) in [(Some(lay.source), l), (lay.mask, ml + l)] {
                let Some(id) = id else {
                    continue;
                };
                if self.parked.contains(&id)
                    || !allowed(id)
                    || self.layers[k..]
                        .iter()
                        .any(|x| x.source == id || x.mask == Some(id))
                    || self.onion.iter().any(|o| o.source == id)
                {
                    continue;
                }
                let Some(s) = self.sources.get_mut(&id) else {
                    continue;
                };
                for t in 0..n {
                    let slot = std::mem::replace(&mut s.slots[t], EMPTY);
                    if slot != EMPTY {
                        self.free.push(slot);
                        freed += 1;
                    }
                    s.hashes[t] = 0;
                }
                s.count = 0;
                // (the frame's table: it shows nothing there now, so moving off isn't a
                // change to composite again; the prefix goes on as it was)
                self.shown[row * n..(row + 1) * n].fill(EMPTY);
                self.parked.insert(id);
            }
        }
        freed
    }

    /// Whether source `id` is moved off the GPU ([`Compositor::park_bottom`]).
    pub fn is_parked(&self, id: u64) -> bool {
        self.parked.contains(&id)
    }

    /// The sources wanted back on the GPU, let go now: they're sent up again as any source
    /// not here is ([`Compositor::has`] says no).
    pub fn take_unpark(&mut self) -> Vec<u64> {
        let ids: Vec<u64> = self.unpark.drain().collect();
        for &id in &ids {
            self.forget(id);
        }
        ids
    }

    /// Whether sources moved off are wanted back for this frame (a change to them, the
    /// layers otherwise, or tiles to make from every layer): if so they're let go now
    /// ([`Compositor::take_unpark`]), for the caller to send up again before the frame's
    /// drawn, and to say the frame once more ([`Compositor::set_frame`]).
    pub fn wants_parked_back(&mut self) -> bool {
        if !self.parked.is_empty() && self.any_dirty {
            let rebuild =
                self.prefix_k == 0 || (0..self.ntiles).any(|t| self.dirty[t] && !self.prefix_ok[t]);
            if rebuild {
                self.unpark_all();
            }
        }
        !self.take_unpark().is_empty()
    }

    /// Every source moved off wanted back.
    fn unpark_all(&mut self) {
        self.unpark.extend(self.parked.iter().copied());
    }

    /// Source `id` moved off: wanted back, and Err for what wanted its pixels now.
    fn parked_err(&mut self, id: u64) -> Result<()> {
        if self.parked.contains(&id) {
            self.unpark.insert(id);
            return Err(Error::Missing(
                "the layer, moved off the GPU (it comes back)",
            ));
        }
        Ok(())
    }

    /// A free slot: a new one, a freed one, or (the atlas full) the atlas grown, or the
    /// sources not wanted in this frame put away, least recently wanted first.
    fn slot(&mut self, gpu: &Gpu) -> Result<u32> {
        if let Some(s) = self.free.pop() {
            return Ok(s);
        }
        if self.top < self.capacity {
            self.top += 1;
            return Ok(self.top - 1);
        }
        if self.capacity < self.max_slots {
            // (a quarter more at a time: doubling would leave up to half of it unused)
            let to = (self.capacity + (self.capacity / 4).max(1024)).min(self.max_slots);
            match self.grow(gpu, to) {
                Ok(()) => return self.slot(gpu),
                Err(e) if e.device_lost() => return Err(e),
                // (the GPU hasn't the memory after all: kept to what there is, and said)
                Err(_) => {
                    self.max_slots = self.capacity;
                    self.memory_short = true;
                }
            }
        }
        let stamp = self.stamp;
        let mut old: Vec<(u64, u64)> = self
            .sources
            .iter()
            .filter(|(_, s)| s.used < stamp && s.count > 0)
            .map(|(id, s)| (s.used, *id))
            .collect();
        old.sort_unstable();
        // a quarter of the atlas at a time (or what there is)
        let want = (self.capacity / 4).max(1) as usize;
        for (_, id) in old {
            self.forget(id);
            if self.free.len() >= want {
                break;
            }
        }
        self.free
            .pop()
            .ok_or(Error::Missing("room for the GPU layers"))
    }

    /// The atlas made bigger (what it holds copied over).
    fn grow(&mut self, gpu: &Gpu, to: u32) -> Result<()> {
        self.upload_now(gpu)?;
        let bigger = Buf::new(
            gpu,
            to as u64 * TILE_BYTES,
            vk::BufferUsageFlags::STORAGE_BUFFER
                | vk::BufferUsageFlags::TRANSFER_DST
                | vk::BufferUsageFlags::TRANSFER_SRC,
            false,
        )?;
        let (from, into, size) = (self.atlas.buffer, bigger.buffer, self.atlas.size);
        gpu.run(|d, cmd| unsafe {
            d.cmd_copy_buffer(cmd, from, into, &[vk::BufferCopy::default().size(size)]);
        })?;
        let old = std::mem::replace(&mut self.atlas, bigger);
        old.destroy(&self.device);
        self.capacity = to;
        self.bind(0);
        Ok(())
    }

    /// What's staged goes up now (the staging buffer is full, or the atlas changes).
    fn upload_now(&mut self, gpu: &Gpu) -> Result<()> {
        if self.staged.is_empty() {
            return Ok(());
        }
        gpu.run(|d, cmd| unsafe { self.record_uploads(d, cmd) })?;
        self.staged.clear();
        self.copies.clear();
        self.staged_at.clear();
        Ok(())
    }

    /// SAFETY: `cmd` is recording, on this device.
    unsafe fn record_uploads(&self, d: &ash::Device, cmd: vk::CommandBuffer) {
        unsafe { self.record_staged(d, cmd) };
        if self.copies.is_empty() {
            return;
        }
        // (tiles copied slot to slot, after what went up: a snapshot of a tile put up now
        // is of it as it was put)
        let regions: Vec<vk::BufferCopy> = self
            .copies
            .iter()
            .map(|&(from, to)| {
                vk::BufferCopy::default()
                    .src_offset(from as u64 * TILE_BYTES)
                    .dst_offset(to as u64 * TILE_BYTES)
                    .size(TILE_BYTES)
            })
            .collect();
        unsafe {
            if !self.staged.is_empty() {
                d.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::DependencyFlags::empty(),
                    &[vk::MemoryBarrier::default()
                        .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                        .dst_access_mask(
                            vk::AccessFlags::TRANSFER_READ | vk::AccessFlags::TRANSFER_WRITE,
                        )],
                    &[],
                    &[],
                );
            }
            d.cmd_copy_buffer(cmd, self.atlas.buffer, self.atlas.buffer, &regions);
        }
    }

    /// What's staged copied into the atlas.
    unsafe fn record_staged(&self, d: &ash::Device, cmd: vk::CommandBuffer) {
        if self.staged.is_empty() {
            return;
        }
        let regions: Vec<vk::BufferCopy> = self
            .staged
            .iter()
            .enumerate()
            .map(|(i, &slot)| {
                vk::BufferCopy::default()
                    .src_offset(i as u64 * TILE_BYTES)
                    .dst_offset(slot as u64 * TILE_BYTES)
                    .size(TILE_BYTES)
            })
            .collect();
        unsafe {
            // (the shader may still read what was there: the run before waited for it)
            d.cmd_copy_buffer(cmd, self.staging.buffer, self.atlas.buffer, &regions);
        }
    }

    /// A source put away: its tiles' slots are free. (Tiles showing it are composited again.)
    pub fn forget(&mut self, id: u64) {
        self.parked.remove(&id);
        self.unpark.remove(&id);
        // (a kept read of it still to do: it's retired, not let go, till that's done)
        if self.kept_read_of(id) {
            if id & RETIRED == 0 {
                self.retire(id);
            }
            return;
        }
        // (reads of it asked for and not run are dropped with it; reads already done stay to
        // be taken: they're pixels read off the GPU, nothing of the source's, and a stroke's
        // last tiles among them are the only copy of its end. Dropped here, the painter kept
        // the layer as it was before the stroke: the lines vanished for whoever drew them,
        // and Draw together sent them with holes, #1145)
        self.asks.retain(|a| a.id != id);
        if let Some(s) = self.sources.remove(&id) {
            for (t, &slot) in s.slots.iter().enumerate() {
                if slot != EMPTY {
                    self.free.push(slot);
                    self.mark(t);
                }
            }
            // (copies from or to its tiles go too: the slots may be reused)
            let gone_slots: std::collections::HashSet<u32> =
                s.slots.iter().copied().filter(|&x| x != EMPTY).collect();
            self.copies
                .retain(|(a, b)| !gone_slots.contains(a) && !gone_slots.contains(b));
            // dabs waiting to be painted into its tiles are dropped (the slots may be reused)
            if let Some(p) = self.dabs.as_mut().map(|d| &mut d.pending)
                && !p.is_empty()
            {
                let gone: std::collections::HashSet<u32> =
                    s.slots.iter().copied().filter(|&x| x != EMPTY).collect();
                p.clear.retain(|c| !gone.contains(c));
                if p.source == Some(id) {
                    // (its dabs, smudging ones with them, go)
                    let clear = std::mem::take(&mut p.clear);
                    *p = Default::default();
                    p.clear = clear;
                } else {
                    p.tiles.retain(|t| !gone.contains(&t.0));
                    p.tile_at = p.tiles.iter().enumerate().map(|(i, t)| (t.0, i)).collect();
                }
            }
            // staged uploads into its slots are dropped: those slots may be reused, and
            // a later upload into the same slot comes after them in order (fine)
        }
    }

    /// Whether a kept read of source `id` is asked for or in the frame being run.
    fn kept_read_of(&self, id: u64) -> bool {
        self.asks.iter().any(|a| a.id == id && a.keep)
            || self.going.iter().any(|g| g.id == id && g.keep)
    }

    /// Source `id`, which a kept read still has to read, put away under an id of its own:
    /// gone as far as anyone asks (the tiles showing it composited again), its tiles, its
    /// waiting dabs and its reads kept till the read is done ([`Compositor::free_retired`]).
    fn retire(&mut self, id: u64) {
        let Some(src) = self.sources.remove(&id) else {
            return;
        };
        let new = RETIRED | self.retire_seq;
        self.retire_seq += 1;
        for (t, &slot) in src.slots.iter().enumerate() {
            if slot != EMPTY {
                self.mark(t);
            }
        }
        self.sources.insert(new, src);
        for a in self.asks.iter_mut().filter(|a| a.id == id) {
            a.id = new;
        }
        for g in self.going.iter_mut().filter(|g| g.id == id) {
            g.id = new;
        }
        // (reads of it already done stay to be taken, as in [`Compositor::forget`])
        if let Some(p) = self.dabs.as_mut().map(|d| &mut d.pending) {
            if p.source == Some(id) {
                p.source = Some(new);
            }
            if p.seq == Some(id) {
                p.seq = Some(new);
            }
        }
    }

    /// Retired sources ([`Compositor::retire`]) whose kept reads are done: let go now.
    fn free_retired(&mut self) {
        let done: Vec<u64> = self
            .sources
            .keys()
            .copied()
            .filter(|&id| id & RETIRED != 0)
            .filter(|&id| !self.kept_read_of(id))
            .collect();
        for id in done {
            self.forget(id);
        }
    }

    /// Every source put away.
    pub fn forget_all(&mut self) {
        let ids: Vec<u64> = self.sources.keys().copied().collect();
        for id in ids {
            self.forget(id);
        }
        self.invalidate_all();
    }

    /// These tiles are composited again.
    pub fn invalidate(&mut self, keys: &[(i32, i32)]) {
        for &k in keys {
            if let Some(t) = self.index(k) {
                self.mark(t);
            }
        }
    }

    /// The whole picture is composited again.
    pub fn invalidate_all(&mut self) {
        self.dirty.fill(true);
        self.prefix_ok.fill(false);
        self.any_dirty = true;
    }

    /// The document's pixels are Display P3 (`true`) or sRGB: P3 ones are shown converted to
    /// sRGB, the screen's space (the layers and what's saved are untouched). A change
    /// composites every tile again.
    pub fn set_p3_display(&mut self, p3: bool) {
        // (on a Display P3 screen, #398, they go as they are)
        let p3 = p3 && !crate::screen_p3();
        if self.p3_display != p3 {
            self.p3_display = p3;
            self.invalidate_all();
        }
    }

    /// This frame's layers (bottom first) and onion skin (farthest first). Every source
    /// must be here ([`Compositor::has`]); a missing one shows as nothing. `gpu` makes the
    /// prefix's memory the first time it's wanted.
    ///
    /// The prefix: the bottom layers unchanged for a few frames (the background, still
    /// layers under the animation) are kept composited, so a frame change composites only
    /// the layers above them. It's exact: the shader goes on from what it kept.
    /// The adjustment layers' changes the next frames' layers number ([`GpuLayer::adjust`]).
    /// A change composites every tile again.
    pub fn set_adjusts(&mut self, adjusts: &[GpuAdjust]) {
        if adjusts != self.adjusts.as_slice() {
            self.adjusts = adjusts.to_vec();
            self.invalidate_all();
        }
    }

    pub fn set_frame(&mut self, gpu: &Gpu, layers: &[GpuLayer], onion: &[OnionLayer]) {
        if self.painting_only {
            return;
        }
        let ml = self.max_layers;
        let layers = &layers[..layers.len().min(ml)];
        let onion = &onion[..onion.len().min(MAX_ONION)];
        // (frames are counted when something changes: a pause doesn't make the layers that
        // change on every other frame look still)
        let now = self.frames + 1;
        let mut changed = [false; MAX_LAYERS];
        for (l, c) in changed.iter_mut().enumerate().take(layers.len()) {
            *c = self.touched.contains(&layers[l].source)
                || layers[l].mask.is_some_and(|m| self.touched.contains(&m));
        }
        self.touched.clear();
        if layers != self.layers.as_slice() || onion != self.onion.as_slice() {
            // (the layers otherwise under the prefix, or a source moved off shown elsewhere
            // now: what's moved off is wanted back, its rows' tables mean other layers now;
            // the frames above changing leave the rows it blanked as they are)
            let k = self.prefix_k;
            let parked = &self.parked;
            let shown_above =
                layers.get(k..).unwrap_or_default().iter().any(|x| {
                    parked.contains(&x.source) || x.mask.is_some_and(|m| parked.contains(&m))
                }) || onion.iter().any(|o| parked.contains(&o.source));
            if layers.len() != self.layers.len()
                || layers.get(..k) != self.layers.get(..k)
                || shown_above
            {
                self.unpark_all();
            }
            let settings = |a: &GpuLayer| (a.opacity, a.blend, a.visible, a.clip, a.adjust);
            if layers.len() != self.layers.len() {
                changed = [true; MAX_LAYERS];
                self.invalidate_all();
            } else {
                for (l, (a, b)) in layers.iter().zip(&self.layers).enumerate() {
                    if settings(a) != settings(b) {
                        changed[l] = true;
                        // (its tiles composited again; the prefix goes if it's in it)
                        self.dirty.fill(true);
                        self.any_dirty = true;
                        if l < self.prefix_k {
                            self.prefix_ok.fill(false);
                        }
                    }
                }
            }
            let same_onion = onion.len() == self.onion.len()
                && onion
                    .iter()
                    .zip(&self.onion)
                    .all(|(a, b)| (a.tint, a.opacity, a.shift) == (b.tint, b.opacity, b.shift));
            if !same_onion {
                self.dirty.fill(true);
                self.any_dirty = true;
            }
            self.layers = layers.to_vec();
            self.onion = onion.to_vec();
            self.in_frame = layers
                .iter()
                .flat_map(|l| [Some(l.source), l.mask])
                .flatten()
                .chain(onion.iter().map(|o| o.source))
                .collect();
        }
        // the slots every tile shows with now, against what it showed with
        let n = self.ntiles;
        let empty = vec![EMPTY; n];
        // (rows past the layers of this frame and the last are empty already)
        let rows = self.layers.len().max(self.rows_used).min(ml);
        self.rows_used = self.layers.len();
        let lists: Vec<(usize, Option<usize>, Option<u64>)> = (0..rows)
            .map(|l| (l, Some(l), self.layers.get(l).map(|x| x.source)))
            .chain((0..rows).map(|l| (ml + l, Some(l), self.layers.get(l).and_then(|x| x.mask))))
            .chain((0..MAX_ONION).map(|e| (2 * ml + e, None, self.onion.get(e).map(|x| x.source))))
            .collect();
        // (a shifted onion entry shows its tiles elsewhere: any change, every tile again)
        let shifted = self.onion.iter().any(OnionLayer::shifted);
        let mut moved_onion = false;
        for (row, layer, src) in lists {
            let slots = src
                .and_then(|id| self.sources.get(&id))
                .map_or(&empty, |s| &s.slots);
            let shown = &mut self.shown[row * n..(row + 1) * n];
            for t in 0..n {
                if shown[t] != slots[t] {
                    shown[t] = slots[t];
                    self.dirty[t] = true;
                    self.any_dirty = true;
                    moved_onion |= shifted && layer.is_none();
                    if let Some(l) = layer {
                        changed[l] = true;
                        if l < self.prefix_k {
                            self.prefix_ok[t] = false;
                        }
                    }
                }
            }
        }
        if moved_onion {
            self.dirty.fill(true);
        }
        if changed.iter().any(|c| *c) {
            self.frames = now;
        }
        for (l, c) in changed.iter().enumerate() {
            if *c {
                self.changed_at[l] = now;
            }
        }
        let now = self.frames;
        // the prefix: the bottom layers unchanged lately (never into a group put together on
        // its own: the prefix is the picture so far, not a group's)
        let mut k = (0..self.layers.len())
            .take_while(|&l| self.changed_at[l] + STABLE_FRAMES <= now && self.layers[l].group == 0)
            .count();
        if k < PREFIX_MIN {
            k = 0;
        }
        if k > 0 && self.prefix.size < self.out.size * 4 {
            match Buf::new(
                gpu,
                self.out.size * 4,
                vk::BufferUsageFlags::STORAGE_BUFFER,
                false,
            ) {
                // (the last frame may still read the one it replaces)
                Ok(b) if gpu.settle().is_ok() => {
                    let old = std::mem::replace(&mut self.prefix, b);
                    old.destroy(&self.device);
                    self.bind(4);
                }
                Ok(b) => {
                    b.destroy(&self.device);
                    k = 0;
                }
                Err(_) => k = 0,
            }
        }
        if k != self.prefix_k {
            self.prefix_k = k;
            self.prefix_ok.fill(false);
            self.unpark_all();
        }
    }

    /// Whether anything is to be composited. (Tiles staged ahead of being shown go up with
    /// the next frame drawn, whenever that is.)
    pub fn pending(&self) -> bool {
        self.any_dirty
    }

    /// The frame's description written for the shader; the tiles to composite listed.
    fn write_frame(&mut self) -> u32 {
        let n = self.ntiles;
        let words =
            unsafe { std::slice::from_raw_parts_mut(self.frame.ptr as *mut u32, self.frame_words) };
        let mut nd = 0usize;
        let mut wait = false;
        if self.any_dirty {
            for t in 0..n {
                if self.dirty[t] {
                    let rebuild = self.prefix_k > 0 && !self.prefix_ok[t];
                    // (made from every layer, some moved off: it waits for them, a frame)
                    if !self.parked.is_empty() && (rebuild || self.prefix_k == 0) {
                        wait = true;
                        continue;
                    }
                    words[DIRTY_AT + nd] = t as u32 | if rebuild { REBUILD } else { 0 };
                    nd += 1;
                    self.dirty[t] = false;
                    self.prefix_ok[t] = true;
                }
            }
            self.any_dirty = wait;
            if wait {
                self.unpark_all();
            }
        }
        words[0] = self.width;
        words[1] = self.height;
        words[2] = self.tiles_x;
        words[3] = n as u32;
        words[4] = self.layers.len() as u32;
        words[5] = self.onion.len() as u32;
        words[6] = nd as u32;
        words[7] = self.prefix_k as u32;
        words[8] = self.p3_display as u32;
        words[9] = self.max_layers as u32;
        for (l, x) in self.layers.iter().enumerate() {
            let at = LAYERS_AT + l * 4;
            words[at] = x.opacity.to_bits();
            words[at + 1] = x.blend;
            words[at + 2] = x.visible as u32
                | (x.clip as u32) << 1
                | (x.adjust.is_some() as u32) << 2
                | ((x.group == 1) as u32) << 3
                | ((x.group == 2) as u32) << 4;
            words[at + 3] = x.adjust.unwrap_or(0);
        }
        for (e, o) in self.onion.iter().enumerate() {
            let at = ONIONS_AT + e * 4;
            words[at] = o.tint[0].to_bits();
            words[at + 1] = o.tint[1].to_bits();
            words[at + 2] = o.tint[2].to_bits();
            words[at + 3] = (o.opacity.min(255) as f32 / 255.0).to_bits();
            let at = ONION_SHIFTS_AT + e * 4;
            let r = o.shift[2].to_radians();
            words[at] = o.shift[0].to_bits();
            words[at + 1] = o.shift[1].to_bits();
            words[at + 2] = r.cos().to_bits();
            words[at + 3] = r.sin().to_bits();
        }
        // the tables: the slots as `set_frame` left them
        let tables = DIRTY_AT + n;
        words[tables..tables + self.shown.len()].copy_from_slice(&self.shown);
        // the adjustments, after them
        let adj = tables + self.shown.len();
        for (k, a) in self.adjusts.iter().take(self.max_layers).enumerate() {
            a.write(&mut words[adj + k * ADJUST_WORDS..adj + (k + 1) * ADJUST_WORDS]);
        }
        self.done = words[DIRTY_AT..DIRTY_AT + nd]
            .iter()
            .map(|t| t & !REBUILD)
            .collect();
        nd as u32
    }

    /// Record this frame's uploads and compositing into `cmd` (the picture ends in `out`,
    /// ready to be copied; [`Compositor::done`] lists its tiles).
    ///
    /// SAFETY: `cmd` is recording on this device; nothing else uses these buffers meanwhile.
    pub(crate) unsafe fn record(&mut self, d: &ash::Device, cmd: vk::CommandBuffer) {
        let uploads = !self.staged.is_empty() || !self.copies.is_empty();
        unsafe { self.record_uploads(d, cmd) };
        self.staged.clear();
        self.copies.clear();
        self.staged_at.clear();
        // brush dabs, into the tiles as they now are (a clone stroke's source where it is now)
        self.refresh_clone();
        let painted = match self.dabs.as_mut() {
            Some(x) => {
                let seq = x.pending.seq.and_then(|id| self.sources.get(&id));
                let slots = seq.map(|s| {
                    (
                        s.slots.as_slice(),
                        self.tiles_x,
                        self.ntiles as u32 / self.tiles_x,
                        self.origin,
                    )
                });
                unsafe { x.record(d, cmd, &self.atlas, slots) }
            }
            None => false,
        };
        // tiles asked to be read, copied out once they're painted (taken after the frame)
        unsafe { self.record_reads(d, cmd) };
        let uploads = uploads && !painted;
        let nd = self.write_frame();
        if nd == 0 {
            return;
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
        if uploads {
            barrier(
                vk::AccessFlags::TRANSFER_WRITE,
                vk::AccessFlags::SHADER_READ,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::COMPUTE_SHADER,
            );
        }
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
            d.cmd_dispatch(cmd, 8, 8, nd);
        }
        barrier(
            vk::AccessFlags::SHADER_WRITE,
            vk::AccessFlags::TRANSFER_READ,
            vk::PipelineStageFlags::COMPUTE_SHADER,
            vk::PipelineStageFlags::TRANSFER,
        );
    }

    /// The tiles composited last, as a copy from `out` into an image of the picture's size:
    /// one rectangle around them (`out` holds the whole picture; one copy is much quicker
    /// than one a tile).
    pub(crate) fn regions(&self) -> Vec<vk::BufferImageCopy> {
        if self.done.is_empty() {
            return Vec::new();
        }
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        for &t in &self.done {
            let (x, y) = ((t % self.tiles_x) * TILE, (t / self.tiles_x) * TILE);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max((x + TILE).min(self.width));
            y1 = y1.max((y + TILE).min(self.height));
        }
        vec![
            vk::BufferImageCopy::default()
                .buffer_offset((y0 as u64 * self.width as u64 + x0 as u64) * 4)
                .buffer_row_length(self.width)
                .image_subresource(super::COLOR_LAYERS)
                .image_offset(vk::Offset3D {
                    x: x0 as i32,
                    y: y0 as i32,
                    z: 0,
                })
                .image_extent(vk::Extent3D {
                    width: x1 - x0,
                    height: y1 - y0,
                    depth: 1,
                }),
        ]
    }

    /// Composite what's pending now and wait (for measuring).
    pub fn composite_pending(&mut self, gpu: &Gpu) -> Result<()> {
        if self.painting_only {
            return Err(Error::Missing("a picture (this compositor only paints)"));
        }
        let r = gpu.run(|d, cmd| unsafe { self.record(d, cmd) });
        self.done.clear();
        self.reads_done(r.is_ok());
        r
    }

    /// Composite every tile now and wait (for measuring: how long the GPU takes).
    pub fn composite_all(&mut self, gpu: &Gpu) -> Result<()> {
        if self.painting_only {
            return Err(Error::Missing("a picture (this compositor only paints)"));
        }
        self.invalidate_all();
        let r = gpu.run(|d, cmd| unsafe { self.record(d, cmd) });
        self.done.clear();
        self.reads_done(r.is_ok());
        r
    }

    /// The dab painter, made when first wanted.
    /// Whether the brush passes are made (their shaders built; see
    /// [`Compositor::prepare_painting`]).
    pub fn painting_ready(&self) -> bool {
        self.dabs.is_some()
    }

    /// The brush passes made now: building their shaders takes a few hundred milliseconds
    /// the first time a driver sees them (a new version of the app, a new driver), so they're
    /// made ahead, not on the first press.
    pub fn prepare_painting(&mut self, gpu: &Gpu) -> Result<()> {
        self.dab_painter(gpu).map(|_| ())
    }

    fn dab_painter(&mut self, gpu: &Gpu) -> Result<&mut super::dabs::Dabs> {
        if self.dabs.is_none() {
            self.dabs = Some(super::dabs::Dabs::new(gpu, &self.atlas)?);
        }
        self.dabs.as_mut().ok_or(Error::Missing("the dab painter"))
    }

    /// A picture brush dabs are textured with (a tip, a dual tip, a grain: 8-bit grey, `w`×`h`),
    /// by an id the caller picks: the number dabs name it by. It goes up with the next painting.
    pub fn picture(&mut self, gpu: &Gpu, id: u64, w: u32, h: u32, px: &[u8]) -> Result<u32> {
        if px.len() != (w * h) as usize {
            return Err(Error::Missing("a picture's pixels"));
        }
        Ok(self.dab_painter(gpu)?.picture(id, w, h, px))
    }

    /// What the dabs painted from now on are held inside (a selection; the shape a stroke
    /// began in): a byte a pixel of the picture (255 in, 0 out, between on a feathered edge),
    /// or nothing. Each dab's paint is held in as it lands, as the brush engine's
    /// `clip_to_selection` holds a stroke's. Err while dabs held otherwise wait to be painted.
    /// Returns its mark ([`Compositor::clip_mark`] says while it's still the one).
    pub fn set_clip(&mut self, gpu: &Gpu, clip: Option<&[u8]>) -> Result<Option<u64>> {
        let (w, h) = (self.width, self.height);
        self.dab_painter(gpu)?
            .set_clip(gpu, clip.map(|px| (w, h, px)))
    }

    /// What clone dabs copy from from now on: source `id` (a copy of the picture as the
    /// stroke began, put up for it), or nothing. Its tiles are looked up as they are when the
    /// dabs are painted.
    pub fn set_clone_source(&mut self, gpu: &Gpu, id: Option<u64>) -> Result<()> {
        self.clone_src = id;
        let th = self.ntiles as u32 / self.tiles_x;
        let tx = self.tiles_x;
        let slots = id
            .and_then(|id| self.sources.get(&id))
            .map(|s| s.slots.clone());
        self.dab_painter(gpu)?
            .set_clone(gpu, slots.as_deref().map(|s| (tx, th, s)))
    }

    /// Source `from`'s tiles at `keys` copied into source `to` (made if new), on the GPU,
    /// with the next uploads: before any dabs waiting are painted. A tile `to` has already
    /// is left as it is (the first copy is the one kept); one `from` hasn't stays empty.
    pub fn snapshot(&mut self, gpu: &Gpu, from: u64, to: u64, keys: &[(i32, i32)]) -> Result<()> {
        self.parked_err(from)?;
        self.parked_err(to)?;
        if !self.sources.contains_key(&from) {
            return Err(Error::Missing("the drawing on the GPU"));
        }
        self.start(to);
        for &k in keys {
            let Some(t) = self.index(k) else {
                continue;
            };
            if self.sources.get(&to).is_none_or(|s| s.slots[t] != EMPTY) {
                continue;
            }
            if self.sources.get(&from).is_none_or(|s| s.slots[t] == EMPTY) {
                continue;
            }
            let slot = self.slot(gpu)?;
            // (making room may have let either go)
            let (Some(src), true) = (
                self.sources
                    .get(&from)
                    .map(|s| s.slots[t])
                    .filter(|&s| s != EMPTY),
                self.sources.contains_key(&to),
            ) else {
                self.free.push(slot);
                return Err(Error::Missing("room for the stroke's snapshot"));
            };
            let hash = self.sources[&from].hashes[t];
            if let Some(s) = self.sources.get_mut(&to) {
                s.slots[t] = slot;
                s.hashes[t] = hash;
                s.count += 1;
            }
            self.copies.push((src, slot));
        }
        Ok(())
    }

    /// Whether dabs held inside something ([`Compositor::set_clip`]) are painted whole and
    /// held in later by [`Compositor::hold`] (a feathered selection's stroke: held in as
    /// the brush engine holds it, the stroke whole over the layer as it began), or held in
    /// as each lands. Not while dabs wait to be painted.
    pub fn set_hold_later(&mut self, gpu: &Gpu, on: bool) -> Result<()> {
        self.dab_painter(gpu)?.set_hold_later(gpu, on)
    }

    /// Source `whole` (a stroke painted whole) held in over source `before` (the layer as
    /// it began) into source `out` at `keys`, after the dabs waiting are painted: each
    /// pixel the stroke's paint by how much the clip ([`Compositor::set_clip`]) takes there.
    pub fn hold(
        &mut self,
        gpu: &Gpu,
        out: u64,
        whole: u64,
        before: u64,
        keys: &[(i32, i32)],
    ) -> Result<()> {
        const LAY_HOLD: u32 = 0x8000_0000;
        self.parked_err(out)?;
        self.parked_err(whole)?;
        self.parked_err(before)?;
        if !self.sources.contains_key(&out) {
            return Err(Error::Missing("the drawing on the GPU"));
        }
        self.dab_painter(gpu)?;
        let head = [0, 1.0f32.to_bits(), LAY_HOLD];
        {
            let p = &self
                .dabs
                .as_ref()
                .ok_or(Error::Missing("the dab painter"))?
                .pending;
            if !p.lays.is_empty() && p.lay_head != head {
                return Err(Error::Missing("the GPU (laid otherwise waiting)"));
            }
        }
        let slot_in =
            |me: &Self, id: u64, t: usize| me.sources.get(&id).map_or(EMPTY, |s| s.slots[t]);
        for &k in keys {
            let Some(t) = self.index(k) else {
                continue;
            };
            let had = slot_in(self, out, t);
            let o = if had != EMPTY {
                had
            } else {
                let slot = self.slot(gpu)?;
                let s = self
                    .sources
                    .get_mut(&out)
                    .ok_or(Error::Missing("the drawing on the GPU"))?;
                s.slots[t] = slot;
                s.count += 1;
                slot
            };
            if let Some(s) = self.sources.get_mut(&out) {
                s.hashes[t] = 0;
            }
            // (the tile's place, 16 bits a side, for the clip)
            let place = ((k.0 as i16 as u16) as u32) | (((k.1 as i16 as u16) as u32) << 16);
            let job = [o, slot_in(self, whole, t), slot_in(self, before, t), place];
            if self.in_frame.contains(&out) {
                self.mark(t);
                self.touched.insert(out);
            }
            let p = &mut self
                .dabs
                .as_mut()
                .ok_or(Error::Missing("the dab painter"))?
                .pending;
            p.lay_head = head;
            p.lays.push(job);
        }
        let n = self.ntiles;
        self.dabs
            .as_mut()
            .ok_or(Error::Missing("the dab painter"))?
            .reserve(gpu, n)?;
        Ok(())
    }

    /// The clone table brought up to date before dabs are painted (the source's tiles may
    /// have moved; gone, there's nothing to copy).
    fn refresh_clone(&mut self) {
        let th = self.ntiles as u32 / self.tiles_x;
        let tx = self.tiles_x;
        let Some(id) = self.clone_src else {
            return;
        };
        let slots = self.sources.get(&id).map(|s| s.slots.clone());
        if let Some(d) = self.dabs.as_mut() {
            d.refresh_clone(slots.as_deref().map(|s| (tx, th, s)));
        }
    }

    /// The mark of what dabs are held inside now (see [`Compositor::set_clip`]; None:
    /// nothing).
    pub fn clip_mark(&self) -> Option<u64> {
        self.dabs.as_ref().and_then(|d| d.clip_mark())
    }

    /// Whether this GPU paints smudging dabs (its workgroups can be big enough).
    pub fn smudges(&mut self, gpu: &Gpu) -> bool {
        self.dab_painter(gpu).is_ok_and(|d| d.smudges())
    }

    /// Whether picture number `n` is still the one with this id (pictures not used for a
    /// while make room for others).
    pub fn picture_is(&self, n: u32, id: u64) -> bool {
        self.dabs.as_ref().is_some_and(|d| d.picture_is(n, id))
    }

    /// Brush dabs ([`crate::DAB_WORDS`] words each, as the brush engine writes them) to paint
    /// into source `id`'s tiles, in order, with the next frame (or [`Compositor::read_tiles`]).
    /// A dab's dual-tip stamps are numbered within `stamps`. The source must be here (its
    /// tiles are painted on); tiles it hasn't yet start clear. Returns the tiles the dabs may
    /// paint (off the picture: left out).
    pub fn paint(
        &mut self,
        gpu: &Gpu,
        id: u64,
        dabs: &[[u32; super::DAB_WORDS]],
        stamps: &[[f32; 3]],
        smudge: &[[u32; super::SMUDGE_WORDS]],
        samples: &[[u32; 4]],
    ) -> Result<Vec<(i32, i32)>> {
        self.parked_err(id)?;
        if !self.sources.contains_key(&id) {
            return Err(Error::Missing("the drawing on the GPU"));
        }
        // (the one-at-a-time pass finds tiles by their place in the picture: a window on an
        // endless page, a sketchbook's, from its origin, #960)
        let seq = super::dabs::needs_seq(dabs, smudge);

        self.dab_painter(gpu)?;
        // (smudging dabs are painted one after another on one source, every dab waiting
        // with them: dabs for another source are painted first, those waiting now, a dual
        // brush's mask beside its smudging buffer, #960)
        {
            let p = &self
                .dabs
                .as_ref()
                .ok_or(Error::Missing("the dab painter"))?
                .pending;
            // (what's left of a source when nothing of it waits isn't another's: a stroke
            // that began on an empty cel and now paints the drawing it made)
            let other = !p.is_empty() && p.source.is_some_and(|s| s != id);
            if other && (p.seq.is_some() || seq) {
                self.paint_waiting(gpu)?;
            }
            if seq
                && !self
                    .dabs
                    .as_ref()
                    .ok_or(Error::Missing("the dab painter"))?
                    .smudges()
            {
                return Err(Error::Missing("smudging on this GPU"));
            }
        }
        let base_smudge = self
            .dabs
            .as_ref()
            .ok_or(Error::Missing("the dab painter"))?
            .pending
            .smudge
            .len() as u32;
        let base_sample = self
            .dabs
            .as_ref()
            .ok_or(Error::Missing("the dab painter"))?
            .pending
            .samples
            .len() as u32;
        let mut keys = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let base_dab = self
            .dabs
            .as_ref()
            .ok_or(Error::Missing("the dab painter"))?
            .pending
            .dabs
            .len() as u32;
        let base_stamp = self
            .dabs
            .as_ref()
            .ok_or(Error::Missing("the dab painter"))?
            .pending
            .stamps
            .len() as u32;
        for (i, w) in dabs.iter().enumerate() {
            let (tx0, ty0, tx1, ty1) = super::dabs::dab_tiles(w);
            for ty in ty0..=ty1 {
                for tx in tx0..=tx1 {
                    let Some(t) = self.index((tx, ty)) else {
                        continue;
                    };
                    let had = self.sources[&id].slots[t];
                    let slot = if had != EMPTY {
                        had
                    } else {
                        let slot = self.slot(gpu)?;
                        let s = self
                            .sources
                            .get_mut(&id)
                            .ok_or(Error::Missing("the drawing on the GPU"))?;
                        s.slots[t] = slot;
                        s.count += 1;
                        self.dabs
                            .as_mut()
                            .ok_or(Error::Missing("the dab painter"))?
                            .pending
                            .clear
                            .push(slot);
                        slot
                    };
                    // (what it holds isn't what any tile put had any more)
                    self.sources
                        .get_mut(&id)
                        .ok_or(Error::Missing("the drawing on the GPU"))?
                        .hashes[t] = 0;
                    let p = &mut self
                        .dabs
                        .as_mut()
                        .ok_or(Error::Missing("the dab painter"))?
                        .pending;
                    let at = match p.tile_at.get(&slot) {
                        Some(&k) => k,
                        None => {
                            p.tiles.push((slot, (tx, ty), Vec::new()));
                            p.tile_at.insert(slot, p.tiles.len() - 1);
                            p.tiles.len() - 1
                        }
                    };
                    p.tiles[at].2.push(base_dab + i as u32);
                    if seen.insert((tx, ty)) {
                        keys.push((tx, ty));
                    }
                    if self.in_frame.contains(&id) {
                        self.mark(t);
                        self.touched.insert(id);
                    }
                }
            }
        }
        let p = &mut self
            .dabs
            .as_mut()
            .ok_or(Error::Missing("the dab painter"))?
            .pending;
        p.dabs.extend(dabs.iter().map(|w| {
            let mut w = *w;
            w[super::dabs::STAMP_FIRST] += base_stamp;
            if w[super::dabs::D_SMUDGE] != u32::MAX {
                w[super::dabs::D_SMUDGE] += base_smudge;
            }
            w
        }));
        p.stamps.extend_from_slice(stamps);
        p.smudge.extend(smudge.iter().map(|w| {
            let mut w = *w;
            w[super::dabs::S_FIRST] += base_sample;
            w
        }));
        p.samples.extend_from_slice(samples);
        p.source = Some(id);
        if seq {
            p.seq = Some(id);
        }
        let n = self.ntiles;
        self.dabs
            .as_mut()
            .ok_or(Error::Missing("the dab painter"))?
            .reserve(gpu, n)?;
        Ok(keys)
    }

    /// A blend stroke's buffer laid over the layer as it was before it, at `keys`, after the
    /// dabs waiting (the `lay` pass): source `out`'s tiles made from source `buffer`'s (thinned
    /// by `dual`'s, a dual brush's mask, as `dual_mode` says: 1 multiply, 2 subtract, 3 hard)
    /// over `before`'s, in blend mode `mode` (the brush engine's `Blend::index`) at
    /// `opacity`, keeping `before`'s alpha with `keep_alpha`. As the brush engine's
    /// `blend_paint_end`. Err while tiles laid otherwise wait.
    #[allow(clippy::too_many_arguments)]
    pub fn lay(
        &mut self,
        gpu: &Gpu,
        out: u64,
        buffer: u64,
        before: u64,
        dual: Option<(u64, u32)>,
        keys: &[(i32, i32)],
        mode: u32,
        opacity: f32,
        keep_alpha: bool,
    ) -> Result<()> {
        self.parked_err(out)?;
        self.parked_err(buffer)?;
        self.parked_err(before)?;
        if !self.sources.contains_key(&out) {
            return Err(Error::Missing("the drawing on the GPU"));
        }
        self.dab_painter(gpu)?;
        let head = [
            mode,
            opacity.to_bits(),
            keep_alpha as u32 | dual.map_or(0, |d| d.1) << 1,
        ];
        {
            let p = &self
                .dabs
                .as_ref()
                .ok_or(Error::Missing("the dab painter"))?
                .pending;
            if !p.lays.is_empty() && p.lay_head != head {
                return Err(Error::Missing("the GPU (laid otherwise waiting)"));
            }
        }
        let slot_in =
            |me: &Self, id: u64, t: usize| me.sources.get(&id).map_or(EMPTY, |s| s.slots[t]);
        for &k in keys {
            let Some(t) = self.index(k) else {
                continue;
            };
            let had = self.sources[&out].slots[t];
            let o = if had != EMPTY {
                had
            } else {
                let slot = self.slot(gpu)?;
                let s = self
                    .sources
                    .get_mut(&out)
                    .ok_or(Error::Missing("the drawing on the GPU"))?;
                s.slots[t] = slot;
                s.count += 1;
                slot
            };
            self.sources
                .get_mut(&out)
                .ok_or(Error::Missing("the drawing on the GPU"))?
                .hashes[t] = 0;
            let job = [
                o,
                slot_in(self, buffer, t),
                slot_in(self, before, t),
                dual.map_or(EMPTY, |d| slot_in(self, d.0, t)),
            ];
            if self.in_frame.contains(&out) {
                self.mark(t);
                self.touched.insert(out);
            }
            let p = &mut self
                .dabs
                .as_mut()
                .ok_or(Error::Missing("the dab painter"))?
                .pending;
            p.lay_head = head;
            p.lays.push(job);
        }
        let n = self.ntiles;
        self.dabs
            .as_mut()
            .ok_or(Error::Missing("the dab painter"))?
            .reserve(gpu, n)?;
        Ok(())
    }

    /// Layer source `layer`'s style (its stroke, drop shadow and outer glow) made into source
    /// `out` at `keys`, as the brush engine's `style::render` makes it: the layer (through
    /// its mask, source `mask`, if given) read in a window `style.pad` around the tiles. What's
    /// waiting (tiles going up, dabs) goes first. Waits for the GPU. Err: the window is too
    /// big for it, or the GPU couldn't.
    pub fn style(
        &mut self,
        gpu: &Gpu,
        layer: u64,
        mask: Option<u64>,
        out: u64,
        keys: &[(i32, i32)],
        style: &super::style::GpuStyle,
    ) -> Result<()> {
        self.parked_err(layer)?;
        self.parked_err(out)?;
        if let Some(m) = mask {
            self.parked_err(m)?;
        }
        if keys.is_empty() {
            return Ok(());
        }
        if !self.sources.contains_key(&out) {
            return Err(Error::Missing("the styled drawing on the GPU"));
        }
        let (tx0, ty0) = (
            keys.iter().map(|k| k.0).min().unwrap_or(0),
            keys.iter().map(|k| k.1).min().unwrap_or(0),
        );
        let (tx1, ty1) = (
            keys.iter().map(|k| k.0).max().unwrap_or(0),
            keys.iter().map(|k| k.1).max().unwrap_or(0),
        );
        let pad = style.pad.max(0);
        let (x0, y0) = (tx0 * TILE as i32 - pad, ty0 * TILE as i32 - pad);
        let (ww, wh) = (
            ((tx1 - tx0 + 1) * TILE as i32 + 2 * pad) as u32,
            ((ty1 - ty0 + 1) * TILE as i32 + 2 * pad) as u32,
        );
        if ww > 4096 || wh > 4096 {
            return Err(Error::Missing("room for the style's window"));
        }
        let fd = |a: i32| a.div_euclid(TILE as i32);
        let (wtx0, wty0) = (fd(x0), fd(y0));
        let (wtx1, wty1) = (fd(x0 + ww as i32 - 1), fd(y0 + wh as i32 - 1));
        let (wtw, wth) = ((wtx1 - wtx0 + 1) as u32, (wty1 - wty0 + 1) as u32);
        let slot_of = |me: &Self, id: u64, k: (i32, i32)| {
            me.index(k)
                .and_then(|t| me.sources.get(&id).map(|s| s.slots[t]))
                .unwrap_or(EMPTY)
        };
        let mut lay = Vec::with_capacity((wtw * wth) as usize);
        let mut msk = Vec::with_capacity((wtw * wth) as usize);
        for ty in wty0..=wty1 {
            for tx in wtx0..=wtx1 {
                lay.push(slot_of(self, layer, (tx, ty)));
                msk.push(mask.map_or(EMPTY, |m| slot_of(self, m, (tx, ty))));
            }
        }
        let (otw, oth) = ((tx1 - tx0 + 1) as u32, (ty1 - ty0 + 1) as u32);
        let mut outs = Vec::with_capacity((otw * oth) as usize);
        for ty in ty0..=ty1 {
            for tx in tx0..=tx1 {
                let Some(t) = self.index((tx, ty)) else {
                    outs.push(EMPTY);
                    continue;
                };
                let had = self.sources[&out].slots[t];
                let slot = if had != EMPTY {
                    had
                } else {
                    let slot = self.slot(gpu)?;
                    let s = self
                        .sources
                        .get_mut(&out)
                        .ok_or(Error::Missing("the drawing on the GPU"))?;
                    s.slots[t] = slot;
                    s.count += 1;
                    slot
                };
                self.sources
                    .get_mut(&out)
                    .ok_or(Error::Missing("the drawing on the GPU"))?
                    .hashes[t] = 0;
                if self.in_frame.contains(&out) {
                    self.mark(t);
                    self.touched.insert(out);
                }
                outs.push(slot);
            }
        }
        if self.styler.is_none() {
            self.styler = Some(super::style::Styler::new(gpu, &self.atlas)?);
        }
        {
            let st = self
                .styler
                .as_mut()
                .ok_or(Error::Missing("the style passes"))?;
            st.bind_atlas(&self.atlas);
            st.prepare(
                gpu,
                (x0, y0, ww, wh),
                (wtx0, wty0, wtw, wth),
                (tx0, ty0, otw, oth),
                style,
                &lay,
                mask.map(|_| msk.as_slice()),
                &outs,
            )?;
        }
        // (the last frame may still read the clone table)
        gpu.settle()?;
        self.refresh_clone();
        let res = gpu.run(|d, cmd| unsafe {
            self.record_uploads(d, cmd);
            if let Some(x) = self.dabs.as_mut() {
                let seq = x.pending.seq.and_then(|id| self.sources.get(&id));
                let slots = seq.map(|s| {
                    (
                        s.slots.as_slice(),
                        self.tiles_x,
                        self.ntiles as u32 / self.tiles_x,
                        self.origin,
                    )
                });
                x.record(d, cmd, &self.atlas, slots);
            }
            // (what went up and was painted, read by the style's passes)
            d.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::TRANSFER | vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::DependencyFlags::empty(),
                &[vk::MemoryBarrier::default()
                    .src_access_mask(
                        vk::AccessFlags::TRANSFER_WRITE | vk::AccessFlags::SHADER_WRITE,
                    )
                    .dst_access_mask(vk::AccessFlags::SHADER_READ | vk::AccessFlags::SHADER_WRITE)],
                &[],
                &[],
            );
            if let Some(st) = self.styler.as_ref() {
                st.record(d, cmd, (ww, wh), otw * oth, style);
            }
        });
        self.staged.clear();
        self.copies.clear();
        self.staged_at.clear();
        res
    }

    /// Dabs waiting to be painted are dropped (a stroke abandoned: its tiles go up again as
    /// they were). New tiles made for them still start clear.
    pub fn drop_dabs(&mut self) {
        if let Some(d) = self.dabs.as_mut() {
            let p = &mut d.pending;
            let clear = std::mem::take(&mut p.clear);
            *p = Default::default();
            p.clear = clear;
        }
    }

    /// Source `id`'s tiles at `keys` read with the next frame, not now: copied out in the
    /// frame's own run, once what's waiting is painted, so nothing waits for the GPU for it.
    /// [`Compositor::take_reads`] has them (with `tag`) once that frame has run; tiles off the
    /// picture are left out, tiles with nothing there come back as None. A compositor that
    /// makes no frame (one that only paints) does them in [`Compositor::flush_reads`].
    pub fn read_later(&mut self, gpu: &Gpu, id: u64, keys: &[(i32, i32)], tag: u64) -> Result<()> {
        self.read_later_as(gpu, id, keys, tag, false)
    }

    /// [`Compositor::read_later`], and its source isn't let go before it's done: a source
    /// put away ([`Compositor::forget`]) with it to do is gone as far as anyone asks, but
    /// its tiles, the dabs waiting to be painted into them and the read stay until the read
    /// is done. (A stroke's last tiles read after it ended: nothing may lose them.)
    pub fn read_later_kept(
        &mut self,
        gpu: &Gpu,
        id: u64,
        keys: &[(i32, i32)],
        tag: u64,
    ) -> Result<()> {
        self.read_later_as(gpu, id, keys, tag, true)
    }

    fn read_later_as(
        &mut self,
        gpu: &Gpu,
        id: u64,
        keys: &[(i32, i32)],
        tag: u64,
        keep: bool,
    ) -> Result<()> {
        self.parked_err(id)?;
        if !self.sources.contains_key(&id) {
            return Err(Error::Missing("the drawing on the GPU"));
        }
        if keys.is_empty() {
            return Ok(());
        }
        let n = self.asks.iter().map(|a| a.keys.len()).sum::<usize>() + keys.len();
        let size = n as u64 * TILE_BYTES;
        if self.later.as_ref().is_none_or(|b| b.size < size) {
            // (the frame that copies into it done first, what it read taken out)
            self.sync.settle()?;
            self.reads_done(true);
            if let Some(old) = self.later.take() {
                old.destroy(&self.device);
            }
            self.later = Some(Buf::for_reading(gpu, size.max(64 * TILE_BYTES) * 5 / 4)?);
        }
        self.asks.push(ReadAsk {
            id,
            tag,
            keys: keys.to_vec(),
            keep,
        });
        Ok(())
    }

    /// The reads asked for ([`Compositor::read_later`]) recorded into `cmd`, after what
    /// paints the tiles.
    ///
    /// SAFETY: `cmd` is recording on this device, after the uploads and dabs it's to see.
    unsafe fn record_reads(&mut self, d: &ash::Device, cmd: vk::CommandBuffer) {
        if self.asks.is_empty() {
            return;
        }
        // (the reads of the frame before, done now (every run settles it first): taken out
        // before the buffer's written again)
        self.reads_done(true);
        let Some(host) = self.later.as_ref().map(|b| b.buffer) else {
            self.asks.clear();
            return;
        };
        let mut regions = Vec::new();
        for a in std::mem::take(&mut self.asks) {
            let Some(src) = self.sources.get(&a.id) else {
                continue;
            };
            let mut held = Vec::new();
            let mut empty = Vec::new();
            for &k in &a.keys {
                let Some(t) = self.index(k) else {
                    continue;
                };
                let slot = src.slots[t];
                if slot == EMPTY {
                    empty.push(k);
                    continue;
                }
                let at = regions.len() as u64;
                regions.push(
                    vk::BufferCopy::default()
                        .src_offset(slot as u64 * TILE_BYTES)
                        .dst_offset(at * TILE_BYTES)
                        .size(TILE_BYTES),
                );
                held.push((k, t, slot, at));
            }
            self.going.push(ReadGoing {
                id: a.id,
                tag: a.tag,
                keep: a.keep,
                held,
                empty,
            });
        }
        if regions.is_empty() {
            return;
        }
        unsafe {
            d.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::TRANSFER | vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[vk::MemoryBarrier::default()
                    .src_access_mask(
                        vk::AccessFlags::TRANSFER_WRITE | vk::AccessFlags::SHADER_WRITE,
                    )
                    .dst_access_mask(vk::AccessFlags::TRANSFER_READ)],
                &[],
                &[],
            );
            d.cmd_copy_buffer(cmd, self.atlas.buffer, host, &regions);
        }
    }

    /// The run that recorded reads is over (`ok`: it ran, and it's done: waited for, or
    /// settled): what they copied is taken out, ready for [`Compositor::take_reads`].
    pub(crate) fn reads_done(&mut self, ok: bool) {
        if self.going.is_empty() {
            return;
        }
        if !ok {
            // (not run: asked for again, never given up while the tiles are there)
            self.reads_again();
            return;
        }
        let going = std::mem::take(&mut self.going);
        let Some(host) = self.later.as_ref() else {
            return;
        };
        host.invalidate(&self.device);
        for g in going {
            let mut out: TilesBack = Vec::with_capacity(g.held.len() + g.empty.len());
            for (k, t, slot, at) in g.held {
                let mut px: Box<TilePx> = Box::new([[[0u16; 4]; 64]; 64]);
                // SAFETY: the mapped buffer holds a tile at each `at`, written and waited for
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        (host.ptr as *const u8).add((at * TILE_BYTES) as usize),
                        px.as_mut_ptr() as *mut u8,
                        TILE_BYTES as usize,
                    );
                }
                // (known again as it is, unless the tile's been let go since)
                if let Some(s) = self.sources.get_mut(&g.id)
                    && s.slots.get(t) == Some(&slot)
                {
                    s.hashes[t] = tile_hash(&px);
                }
                out.push((k, (!blank(&px)).then_some(px)));
            }
            out.extend(g.empty.into_iter().map(|k| (k, None)));
            self.ready.push((g.tag, g.id, out));
        }
        self.free_retired();
    }

    /// The reads asked for with `tag` that are done ([`Compositor::read_later`]), in the
    /// order asked (None: none yet). Reads done with other tags stay for theirs (a frame
    /// may finish another's between two takes; [`Compositor::drop_reads`] clears them).
    pub fn take_reads(&mut self, tag: u64) -> Option<TilesBack> {
        self.reads_check();
        let mut got: Option<TilesBack> = None;
        let mut rest = Vec::new();
        for (t, id, tiles) in std::mem::take(&mut self.ready) {
            if t == tag {
                got.get_or_insert_with(Vec::new).extend(tiles);
            } else {
                rest.push((t, id, tiles));
            }
        }
        self.ready = rest;
        got
    }

    /// Whether reads are asked for and not yet done (they go with the next frame, or
    /// [`Compositor::flush_reads`]).
    pub fn reads_waiting(&self) -> bool {
        !self.asks.is_empty() || !self.going.is_empty()
    }

    /// The reads the frame in flight took, taken out if it's done (without waiting); gone
    /// if it failed.
    fn reads_check(&mut self) {
        if self.going.is_empty() {
            return;
        }
        match self.sync.done() {
            Ok(true) => self.reads_done(true),
            Ok(false) => {}
            Err(_) => self.reads_again(),
        }
    }

    /// The frame that took reads wasn't submitted (or failed): its reads are asked for again,
    /// to go with the next frame or [`Compositor::flush_reads`]. The tiles are still on the
    /// GPU; given up, a stroke's last tiles were lost with them (#1145).
    pub(crate) fn reads_lost(&mut self) {
        self.reads_again();
    }

    fn reads_again(&mut self) {
        for g in std::mem::take(&mut self.going) {
            if !self.sources.contains_key(&g.id) {
                continue;
            }
            let keys: Vec<(i32, i32)> = g
                .held
                .iter()
                .map(|h| h.0)
                .chain(g.empty.iter().copied())
                .collect();
            self.asks.push(ReadAsk {
                id: g.id,
                tag: g.tag,
                keys,
                keep: g.keep,
            });
        }
        self.free_retired();
    }

    /// The reads asked for done now, with what's waiting to be painted, and waited for: for a
    /// compositor that makes no frame (one that only paints), or when no frame took them.
    pub fn flush_reads(&mut self, gpu: &Gpu) -> Result<()> {
        // (reads a frame took that the GPU may still be running: waited for, so they're
        // ready to take, not given up as lost while the frame finishes, #1145)
        if !self.going.is_empty() {
            self.sync.settle()?;
            self.reads_done(true);
        }
        if self.asks.is_empty() {
            return Ok(());
        }
        self.paint_waiting(gpu)
    }

    /// What's waiting (tiles going up, dabs, reads asked for) done now, and waited for: a
    /// compositor that makes no frame (one that only paints) has nothing else to do it.
    pub fn paint_waiting(&mut self, gpu: &Gpu) -> Result<()> {
        let dabs = self.dabs.as_ref().is_some_and(|d| !d.pending.is_empty());
        if !dabs && self.asks.is_empty() && self.staged.is_empty() {
            return Ok(());
        }
        // (the last frame may still read the clone table)
        gpu.settle()?;
        self.refresh_clone();
        let res = gpu.run(|d, cmd| unsafe {
            self.record_uploads(d, cmd);
            if let Some(x) = self.dabs.as_mut() {
                let seq = x.pending.seq.and_then(|id| self.sources.get(&id));
                let slots = seq.map(|s| {
                    (
                        s.slots.as_slice(),
                        self.tiles_x,
                        self.ntiles as u32 / self.tiles_x,
                        self.origin,
                    )
                });
                x.record(d, cmd, &self.atlas, slots);
            }
            self.record_reads(d, cmd);
        });
        self.staged.clear();
        self.copies.clear();
        self.staged_at.clear();
        self.reads_done(res.is_ok());
        res
    }

    /// Reads asked for and not taken are dropped (a stroke over).
    pub fn drop_reads(&mut self) {
        self.asks.clear();
        self.ready.clear();
        self.free_retired();
    }

    /// Source `id`'s tiles at `keys` as they are on the GPU now (what's waiting painted
    /// first): None where there's nothing; tiles off the picture left out. Each is known again as it is (a tile put as it is
    /// isn't uploaded). Waits for the GPU.
    pub fn read_tiles(&mut self, gpu: &Gpu, id: u64, keys: &[(i32, i32)]) -> Result<TilesBack> {
        self.parked_err(id)?;
        let Some(src) = self.sources.get(&id) else {
            return Err(Error::Missing("the drawing on the GPU"));
        };
        self.reads_waited += 1;
        let held: Vec<((i32, i32), usize, u32)> = keys
            .iter()
            .filter_map(|&k| {
                let t = self.index(k)?;
                (src.slots[t] != EMPTY).then(|| (k, t, src.slots[t]))
            })
            .collect();
        let size = (held.len().max(1) as u64) * TILE_BYTES;
        if self.back.as_ref().is_none_or(|b| b.size < size) {
            if let Some(old) = self.back.take() {
                old.destroy(&self.device);
            }
            // (a little over, so a longer stroke next doesn't make another)
            self.back = Some(Buf::for_reading(gpu, size.max(64 * TILE_BYTES) * 5 / 4)?);
        }
        let host = self
            .back
            .take()
            .ok_or(Error::Missing("the buffer tiles are read into"))?;
        let atlas = self.atlas.buffer;
        let regions: Vec<vk::BufferCopy> = held
            .iter()
            .enumerate()
            .map(|(i, (_, _, slot))| {
                vk::BufferCopy::default()
                    .src_offset(*slot as u64 * TILE_BYTES)
                    .dst_offset(i as u64 * TILE_BYTES)
                    .size(TILE_BYTES)
            })
            .collect();
        // (the last frame may still read the clone table)
        gpu.settle()?;
        self.refresh_clone();
        let res = gpu.run(|d, cmd| unsafe {
            let uploads = !self.staged.is_empty() || !self.copies.is_empty();
            self.record_uploads(d, cmd);
            let painted = match self.dabs.as_mut() {
                Some(x) => {
                    let seq = x.pending.seq.and_then(|id| self.sources.get(&id));
                    let slots = seq.map(|s| {
                        (
                            s.slots.as_slice(),
                            self.tiles_x,
                            self.ntiles as u32 / self.tiles_x,
                            self.origin,
                        )
                    });
                    x.record(d, cmd, &self.atlas, slots)
                }
                None => false,
            };
            if uploads && !painted {
                d.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::DependencyFlags::empty(),
                    &[vk::MemoryBarrier::default()
                        .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                        .dst_access_mask(vk::AccessFlags::TRANSFER_READ)],
                    &[],
                    &[],
                );
            }
            if !regions.is_empty() {
                d.cmd_copy_buffer(cmd, atlas, host.buffer, &regions);
            }
        });
        self.staged.clear();
        self.copies.clear();
        self.staged_at.clear();
        host.invalidate(&self.device);
        let out = res.map(|_| {
            let mut out: TilesBack = Vec::with_capacity(keys.len());
            for (i, (k, t, _)) in held.iter().enumerate() {
                let mut px: Box<TilePx> = Box::new([[[0u16; 4]; 64]; 64]);
                // SAFETY: the mapped buffer holds a tile at each `i`, written and waited for
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        (host.ptr as *const u8).add(i * TILE_BYTES as usize),
                        px.as_mut_ptr() as *mut u8,
                        TILE_BYTES as usize,
                    );
                }
                let blank = blank(&px);
                if let Some(s) = self.sources.get_mut(&id) {
                    s.hashes[*t] = tile_hash(&px);
                }
                out.push((*k, (!blank).then_some(px)));
            }
            // (tiles off the picture aren't the GPU's: left out)
            for &k in keys {
                if self.index(k).is_some() && !held.iter().any(|h| h.0 == k) {
                    out.push((k, None));
                }
            }
            out
        });
        self.back = Some(host);
        out
    }

    /// The picture as it is on the GPU now (straight RGBA8, rows packed): for checks.
    /// Composites what's pending first.
    pub fn read_back(&mut self, gpu: &Gpu) -> Result<Vec<u8>> {
        let size = self.out.size;
        let host = Buf::for_reading(gpu, size)?;
        let out = self.out.buffer;
        let res = gpu.run(|d, cmd| unsafe {
            self.record(d, cmd);
            d.cmd_copy_buffer(
                cmd,
                out,
                host.buffer,
                &[vk::BufferCopy::default().size(size)],
            );
        });
        self.done.clear();
        host.invalidate(&self.device);
        let px = res.map(|_| {
            // SAFETY: the mapped buffer holds `size` bytes, written and waited for
            let b = unsafe { std::slice::from_raw_parts(host.ptr as *const u8, size as usize) };
            b.as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[2], p[1], p[0], p[3]])
                .collect()
        });
        host.destroy(&self.device);
        px
    }
}

impl Drop for Compositor {
    fn drop(&mut self) {
        // SAFETY: made by this device, destroyed once, after the GPU is idle
        unsafe {
            let d = &self.device;
            let _ = d.device_wait_idle();
            for b in [
                &self.atlas,
                &self.staging,
                &self.frame,
                &self.lut,
                &self.out,
                &self.prefix,
            ] {
                b.destroy(d);
            }
            for b in [&self.back, &self.later].into_iter().flatten() {
                b.destroy(d);
            }
            d.destroy_descriptor_pool(self.pool, None);
            d.destroy_pipeline(self.pipeline, None);
            d.destroy_pipeline_layout(self.layout, None);
            d.destroy_descriptor_set_layout(self.set_layout, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The frame description's layout here and in the shader are the same.
    #[test]
    fn the_shader_reads_the_frame_as_it_is_written() {
        let wgsl = include_str!("../shaders/layers.wgsl");
        for (name, at) in [
            ("LAYERS", LAYERS_AT),
            ("ONIONS", ONIONS_AT),
            ("ONION_SHIFTS", ONION_SHIFTS_AT),
            ("DIRTY", DIRTY_AT),
        ] {
            let line = format!("const {name}: u32 = {at}u;");
            assert!(wgsl.contains(&line), "the shader has `{line}`");
        }
        assert!(wgsl.contains("const H_ML: u32 = 9u;"));
        assert!(wgsl.contains("let mask_table = colour_table + ml * nt;"));
    }

    #[test]
    fn big_canvases_keep_fewer_layers_on_the_gpu() {
        assert_eq!(max_layers_for(1920, 1080), MAX_LAYERS);
        assert_eq!(max_layers_for(3840, 2160), MAX_LAYERS);
        assert_eq!(max_layers_for(16384, 16384), BIG_CANVAS_LAYERS);
        // (a frame's description for the biggest canvas: under 20 MB)
        let ntiles = (16384usize / 64) * (16384 / 64);
        let words = DIRTY_AT + ntiles * (1 + 2 * BIG_CANVAS_LAYERS + MAX_ONION);
        assert!(words * 4 < 20 << 20);
        // (and the most tiles that keep 128: under 10 MB)
        let words = DIRTY_AT + BIG_CANVAS_TILES * (1 + 2 * MAX_LAYERS + MAX_ONION);
        assert!(words * 4 < 10 << 20);
    }
}
