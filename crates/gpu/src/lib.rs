//! The native app's GPU, through Vulkan (the `ash` bindings, the system's loader opened at
//! run time): a device on the best GPU, the interface's renderer, the layers' compositor,
//! and the images frames are drawn into.
//!
//! - **Portable:** the device, [`Renderer2d`], [`Compositor`], [`Canvas`] and [`FrameImage`]
//!   (a plain image to draw a frame into, off-screen or for a platform's swapchain).
//! - **Linux only** ([`dmabuf`]): images the compositor shows as they are ([`DmabufImage`]:
//!   exported as dmabufs, tiled with a DRM format modifier both sides support), and the
//!   device extensions they need.
//!
//! No Vulkan on the machine (no loader, or no device) is an error, not a crash: tests skip.

use std::ffi::CStr;

use ash::vk;

#[derive(Debug)]
pub enum Error {
    /// no Vulkan loader on this machine
    NoLoader(String),
    /// no GPU device that can do what's needed
    NoDevice(String),
    /// a Vulkan call failed
    Vk(&'static str, vk::Result),
    Missing(&'static str),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NoLoader(e) => write!(f, "no Vulkan loader: {e}"),
            Error::NoDevice(e) => write!(f, "no usable GPU: {e}"),
            Error::Vk(call, r) => write!(f, "{call} failed ({r})"),
            Error::Missing(what) => write!(f, "missing: {what}"),
        }
    }
}

impl std::error::Error for Error {}

/// The frame the GPU may still be drawing: submitted by [`Gpu::submit_frame`] and not
/// waited for, so the window's thread goes on (reading input, the brush, the next frame's
/// layout) while the GPU draws it. Whatever writes into memory the GPU reads, or lets
/// something go that it uses, [settles](FrameSync::settle) it first: waits for it only if
/// it isn't done yet.
pub(crate) struct FrameSync {
    device: ash::Device,
    fence: vk::Fence,
    /// a frame is submitted and not yet known to be done
    busy: std::sync::atomic::AtomicBool,
    /// image views the frame in flight draws through, let go once it's done
    retire: std::sync::Mutex<Vec<vk::ImageView>>,
}

impl FrameSync {
    /// Wait for the frame in flight, if there is one and it isn't done.
    pub(crate) fn settle(&self) -> Result<()> {
        use std::sync::atomic::Ordering;
        if self.busy.load(Ordering::Acquire) {
            // SAFETY: the fence is this device's, submitted with the frame
            unsafe {
                self.device
                    .wait_for_fences(&[self.fence], true, 5_000_000_000)
                    .ctx("vkWaitForFences")?;
                self.device
                    .reset_fences(&[self.fence])
                    .ctx("vkResetFences")?;
            }
            self.busy.store(false, Ordering::Release);
        }
        self.let_go();
        Ok(())
    }

    /// Whether the frame in flight is done (none is: true), without waiting.
    pub(crate) fn done(&self) -> Result<bool> {
        use std::sync::atomic::Ordering;
        if !self.busy.load(Ordering::Acquire) {
            return Ok(true);
        }
        // SAFETY: the fence is this device's
        match unsafe { self.device.get_fence_status(self.fence) } {
            Ok(true) => self.settle().map(|_| true),
            Ok(false) => Ok(false),
            Err(e) => Err(Error::Vk("vkGetFenceStatus", e)),
        }
    }

    fn let_go(&self) {
        let views = std::mem::take(&mut *self.retire.lock().unwrap_or_else(|e| e.into_inner()));
        for v in views {
            // SAFETY: made by this device; the frame that used it is done
            unsafe { self.device.destroy_image_view(v, None) };
        }
    }
}

impl Error {
    /// Whether the graphics device was lost (the driver reset, or the card went away):
    /// everything made on it is gone, and a new device is needed.
    pub fn device_lost(&self) -> bool {
        matches!(self, Error::Vk(_, vk::Result::ERROR_DEVICE_LOST))
    }

    /// A device lost on purpose (checks, and `KRAYUMI_LOSE_DEVICE_AFTER`: the app's way
    /// back is tried without a driver reset).
    pub fn simulated_device_lost() -> Error {
        Error::Vk("a simulated device loss", vk::Result::ERROR_DEVICE_LOST)
    }

    /// Any other Vulkan failure (checks).
    pub fn simulated_out_of_memory() -> Error {
        Error::Vk(
            "a simulated failure",
            vk::Result::ERROR_OUT_OF_DEVICE_MEMORY,
        )
    }
}

pub type Result<T> = std::result::Result<T, Error>;

trait Ctx<T> {
    fn ctx(self, call: &'static str) -> Result<T>;
}
impl<T> Ctx<T> for std::result::Result<T, vk::Result> {
    fn ctx(self, call: &'static str) -> Result<T> {
        self.map_err(|e| Error::Vk(call, e))
    }
}

mod adjust;
mod dabs;
#[cfg(target_os = "linux")]
pub mod dmabuf;
mod draw2d;
mod layers;
mod plugin_filter;
mod style;
#[cfg(windows)]
pub mod swapchain;
pub use adjust::{AdjustJob, Adjuster};
pub use dabs::{DAB_WORDS, NO_PICTURE, SMUDGE_WORDS, dab_reach, dab_tiles, wide_dabs};
#[cfg(target_os = "linux")]
pub use dmabuf::{DRM_FORMAT_ARGB8888, DRM_FORMAT_XRGB8888, DmabufImage};
pub use draw2d::{ATLAS_SIZE, Quad, Renderer2d, frost_from_canvas, set_cycle};

/// The window is shown as Display P3 (#398): the interface is drawn in P3 numbers, and
/// a Display P3 document's pixels go to the screen as they are (not converted to sRGB).
static SCREEN_P3: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The window is shown as Display P3 (`true`, a wide screen) or sRGB, from the next frame.
/// Canvases and the compositor check it when their space is next set.
pub fn set_screen_p3(on: bool) {
    SCREEN_P3.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Whether the window is shown as Display P3 ([`set_screen_p3`]).
pub fn screen_p3() -> bool {
    SCREEN_P3.load(std::sync::atomic::Ordering::Relaxed)
}
pub use plugin_filter::PluginFilter;

/// Where the interface's pictures and glyphs go: the renderer's atlas, or nowhere (an
/// interface built with no GPU, for checks of what it shows: its accessibility tree).
pub trait Atlas {
    /// Pixels (premultiplied RGBA8, rows packed) into the atlas at (x, y).
    fn atlas_put(&mut self, x: u32, y: u32, w: u32, h: u32, rgba: &[u8]);
}

impl Atlas for Renderer2d {
    fn atlas_put(&mut self, x: u32, y: u32, w: u32, h: u32, rgba: &[u8]) {
        self.atlas_put_now(x, y, w, h, rgba);
    }
}

/// An atlas that keeps nothing: the interface built without a GPU.
#[derive(Debug, Default)]
pub struct NoAtlas;

impl Atlas for NoAtlas {
    fn atlas_put(&mut self, _: u32, _: u32, _: u32, _: u32, _: &[u8]) {}
}
pub use layers::{
    Compositor, GpuAdjust, GpuLayer, MAX_GROUP_DEPTH, MAX_LAYERS as MAX_GPU_LAYERS, OnionLayer,
    TILE_BYTES, TilePx, TilesBack, max_layers_for as max_gpu_layers_for, tile_hash,
};
pub use style::{GpuStyle, ShadowNumbers};

/// The device extensions the platform's presentation needs (Linux: handing images to the
/// compositor as dmabufs; elsewhere none yet: frames are plain images).
#[cfg(target_os = "linux")]
const DEVICE_EXTENSIONS: &[&CStr] = dmabuf::DEVICE_EXTENSIONS;
#[cfg(windows)]
const DEVICE_EXTENSIONS: &[&CStr] = &[ash::khr::swapchain::NAME];
#[cfg(not(any(target_os = "linux", windows)))]
const DEVICE_EXTENSIONS: &[&CStr] = &[];

/// The device extensions wanted: presentation's, or none with `KRAYUMI_GPU_HEADLESS` set
/// (tests on a GPU that can't show frames, as a software one on CI: nothing is shown).
fn device_extensions() -> &'static [&'static CStr] {
    if std::env::var_os("KRAYUMI_GPU_HEADLESS").is_some() {
        &[]
    } else {
        DEVICE_EXTENSIONS
    }
}

/// The instance extensions presentation needs (Windows: a surface on a window).
#[cfg(windows)]
const INSTANCE_EXTENSIONS: &[&CStr] = &[ash::khr::surface::NAME, ash::khr::win32_surface::NAME];
#[cfg(not(windows))]
const INSTANCE_EXTENSIONS: &[&CStr] = &[];

/// What the chosen GPU is.
#[derive(Debug, Clone)]
pub struct GpuInfo {
    pub name: String,
    pub discrete: bool,
    pub api_version: (u32, u32, u32),
    /// its DRM render node (major, minor): matched against the compositor's main device
    pub render_node: Option<(i64, i64)>,
}

/// A GPU, ready to work: one queue that does graphics and transfers.
pub struct Gpu {
    _entry: ash::Entry,
    instance: ash::Instance,
    physical: vk::PhysicalDevice,
    device: ash::Device,
    #[cfg(target_os = "linux")]
    memory_fd: ash::khr::external_memory_fd::Device,
    #[cfg(target_os = "linux")]
    modifier_fns: ash::ext::image_drm_format_modifier::Device,
    queue: vk::Queue,
    family: u32,
    pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
    fence: vk::Fence,
    /// the frames' own command buffer, and what says when the last one's done
    frame_cmd: vk::CommandBuffer,
    pub(crate) sync: std::sync::Arc<FrameSync>,
    /// Linux: signalled by a frame, handed to the compositor with the frame's dmabuf as a
    /// sync file (None: the driver can't; frames are waited for before they're shown)
    #[cfg(target_os = "linux")]
    frame_done: Option<(vk::Semaphore, ash::khr::external_semaphore_fd::Device)>,
    memory: vk::PhysicalDeviceMemoryProperties,
    /// the driver says how much of the GPU's memory the app may use ([`Gpu::memory_budget`])
    has_memory_budget: bool,
    /// what the driver made of the shaders, kept between runs ([`Gpu::load_pipeline_cache`]):
    /// null until loaded
    pub(crate) pipeline_cache: vk::PipelineCache,
    /// where it's kept
    cache_file: Option<std::path::PathBuf>,
    pub info: GpuInfo,
}

impl Gpu {
    /// The best GPU here (a discrete one first) that can do what the platform's presentation
    /// needs (on Linux: export images to the compositor).
    /// The widest picture (texture) side the device takes, px.
    pub fn max_image_side(&self) -> u32 {
        // SAFETY: the instance and the physical device live as long as `self`
        unsafe { self.instance.get_physical_device_properties(self.physical) }
            .limits
            .max_image_dimension2_d
    }

    /// The GPU's own memory (its biggest device-local heap): how much of it the app may use
    /// now and how much it uses, bytes: the driver's figures where it gives them
    /// (`VK_EXT_memory_budget`: what's left to this app after everything else on the
    /// machine), else the heap's whole size and nothing used.
    pub fn memory_budget(&self) -> (u64, u64) {
        let heaps = &self.memory.memory_heaps[..self.memory.memory_heap_count as usize];
        let Some((i, h)) = heaps
            .iter()
            .enumerate()
            .filter(|(_, h)| h.flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL))
            .max_by_key(|(_, h)| h.size)
        else {
            return (0, 0);
        };
        if self.has_memory_budget {
            let mut b = vk::PhysicalDeviceMemoryBudgetPropertiesEXT::default();
            let mut p = vk::PhysicalDeviceMemoryProperties2::default().push_next(&mut b);
            // SAFETY: a query on this instance's device, the extension there
            unsafe {
                self.instance
                    .get_physical_device_memory_properties2(self.physical, &mut p)
            };
            if b.heap_budget[i] > 0 {
                return (b.heap_budget[i], b.heap_usage[i]);
            }
        }
        (h.size, 0)
    }

    /// The biggest storage buffer a shader may see at once, bytes.
    pub fn max_storage_buffer(&self) -> u64 {
        // SAFETY: the instance and the physical device live as long as `self`
        u64::from(
            unsafe { self.instance.get_physical_device_properties(self.physical) }
                .limits
                .max_storage_buffer_range,
        )
    }

    pub fn new() -> Result<Gpu> {
        // SAFETY: the loader is the system's; every call below follows the Vulkan spec
        let entry = unsafe { ash::Entry::load() }.map_err(|e| Error::NoLoader(e.to_string()))?;
        let app = vk::ApplicationInfo::default()
            .application_name(c"Krayumi")
            .engine_name(c"Krayumi")
            .api_version(vk::make_api_version(0, 1, 3, 0));
        #[allow(unused_mut)]
        let mut inst_exts: Vec<_> = INSTANCE_EXTENSIONS.iter().map(|e| e.as_ptr()).collect();
        // (Windows: a swapchain in Display P3 where the driver has one, #398)
        #[cfg(windows)]
        if unsafe { entry.enumerate_instance_extension_properties(None) }.is_ok_and(|v| {
            v.iter()
                .any(|e| e.extension_name_as_c_str() == Ok(ash::ext::swapchain_colorspace::NAME))
        }) {
            inst_exts.push(ash::ext::swapchain_colorspace::NAME.as_ptr());
        }
        let instance = match unsafe {
            entry.create_instance(
                &vk::InstanceCreateInfo::default()
                    .application_info(&app)
                    .enabled_extension_names(&inst_exts),
                None,
            )
        } {
            Ok(i) => i,
            // a loader with no driver behind it (as on machines without a GPU)
            Err(vk::Result::ERROR_INCOMPATIBLE_DRIVER) => {
                return Err(Error::NoDevice("no Vulkan driver".into()));
            }
            Err(e) => return Err(Error::Vk("vkCreateInstance", e)),
        };
        let mut devices =
            unsafe { instance.enumerate_physical_devices() }.ctx("vkEnumeratePhysicalDevices")?;
        let rank =
            |p: vk::PhysicalDevice| match unsafe { instance.get_physical_device_properties(p) }
                .device_type
            {
                vk::PhysicalDeviceType::DISCRETE_GPU => 0,
                vk::PhysicalDeviceType::INTEGRATED_GPU => 1,
                vk::PhysicalDeviceType::CPU => 3,
                _ => 2,
            };
        devices.sort_by_key(|&p| rank(p));
        let mut why = Vec::new();
        for physical in devices {
            match Self::open(&entry, &instance, physical) {
                Ok((device, family, info)) => {
                    return Self::finish(entry, instance, physical, device, family, info);
                }
                Err(e) => why.push(e.to_string()),
            }
        }
        unsafe { instance.destroy_instance(None) };
        Err(Error::NoDevice(if why.is_empty() {
            "no devices".into()
        } else {
            why.join("; ")
        }))
    }

    fn open(
        _entry: &ash::Entry,
        instance: &ash::Instance,
        physical: vk::PhysicalDevice,
    ) -> Result<(ash::Device, u32, GpuInfo)> {
        let props = unsafe { instance.get_physical_device_properties(physical) };
        let name = props
            .device_name_as_c_str()
            .map_or("?".into(), |n| n.to_string_lossy().into_owned());
        let exts = unsafe { instance.enumerate_device_extension_properties(physical) }
            .ctx("vkEnumerateDeviceExtensionProperties")?;
        for want in device_extensions() {
            if !exts
                .iter()
                .any(|e| e.extension_name_as_c_str() == Ok(*want))
            {
                return Err(Error::NoDevice(format!(
                    "{name} has no {}",
                    want.to_string_lossy()
                )));
            }
        }
        let family = unsafe { instance.get_physical_device_queue_family_properties(physical) }
            .iter()
            .position(|f| f.queue_flags.contains(vk::QueueFlags::GRAPHICS))
            .ok_or_else(|| Error::NoDevice(format!("{name} has no graphics queue")))?
            as u32;
        let prio = [1.0];
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(family)
            .queue_priorities(&prio)];
        #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
        let mut ext_ptrs: Vec<_> = device_extensions().iter().map(|e| e.as_ptr()).collect();
        // (Linux: a frame's end handed to the compositor as a sync file, where the driver can)
        #[cfg(target_os = "linux")]
        if !device_extensions().is_empty()
            && exts
                .iter()
                .any(|e| e.extension_name_as_c_str() == Ok(ash::khr::external_semaphore_fd::NAME))
        {
            ext_ptrs.push(ash::khr::external_semaphore_fd::NAME.as_ptr());
        }
        // dynamic rendering (Vulkan 1.3): the interface draws without render-pass objects
        let mut v13 = vk::PhysicalDeviceVulkan13Features::default().dynamic_rendering(true);
        let dci = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queues)
            .enabled_extension_names(&ext_ptrs)
            .push_next(&mut v13);
        let device =
            unsafe { instance.create_device(physical, &dci, None) }.ctx("vkCreateDevice")?;

        #[cfg(target_os = "linux")]
        let render_node = dmabuf::render_node(instance, physical);
        #[cfg(not(target_os = "linux"))]
        let render_node = None;
        let v = props.api_version;
        let info = GpuInfo {
            name,
            discrete: props.device_type == vk::PhysicalDeviceType::DISCRETE_GPU,
            api_version: (
                vk::api_version_major(v),
                vk::api_version_minor(v),
                vk::api_version_patch(v),
            ),
            render_node,
        };
        Ok((device, family, info))
    }

    fn finish(
        entry: ash::Entry,
        instance: ash::Instance,
        physical: vk::PhysicalDevice,
        device: ash::Device,
        family: u32,
        info: GpuInfo,
    ) -> Result<Gpu> {
        let queue = unsafe { device.get_device_queue(family, 0) };
        let pool = unsafe {
            device.create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
                    .queue_family_index(family),
                None,
            )
        }
        .ctx("vkCreateCommandPool")?;
        let cmd = unsafe {
            device.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(2),
            )
        }
        .ctx("vkAllocateCommandBuffers")?;
        let (cmd, frame_cmd) = (cmd[0], cmd[1]);
        let fence = unsafe { device.create_fence(&vk::FenceCreateInfo::default(), None) }
            .ctx("vkCreateFence")?;
        let frame_fence = unsafe { device.create_fence(&vk::FenceCreateInfo::default(), None) }
            .ctx("vkCreateFence")?;
        let sync = std::sync::Arc::new(FrameSync {
            device: device.clone(),
            fence: frame_fence,
            busy: Default::default(),
            retire: Default::default(),
        });
        #[cfg(target_os = "linux")]
        let frame_done = frame_semaphore(&instance, physical, &device);
        let memory = unsafe { instance.get_physical_device_memory_properties(physical) };
        let has_memory_budget = unsafe { instance.enumerate_device_extension_properties(physical) }
            .is_ok_and(|exts| {
                exts.iter()
                    .any(|e| e.extension_name_as_c_str() == Ok(ash::ext::memory_budget::NAME))
            });
        #[cfg(target_os = "linux")]
        let memory_fd = ash::khr::external_memory_fd::Device::new(&instance, &device);
        #[cfg(target_os = "linux")]
        let modifier_fns = ash::ext::image_drm_format_modifier::Device::new(&instance, &device);
        Ok(Gpu {
            _entry: entry,
            instance,
            physical,
            device,
            #[cfg(target_os = "linux")]
            memory_fd,
            #[cfg(target_os = "linux")]
            modifier_fns,
            queue,
            family,
            pool,
            cmd,
            fence,
            frame_cmd,
            sync,
            #[cfg(target_os = "linux")]
            frame_done,
            memory,
            has_memory_budget,
            pipeline_cache: vk::PipelineCache::null(),
            cache_file: None,
            info,
        })
    }

    fn memory_type(&self, bits: u32, want: vk::MemoryPropertyFlags) -> Option<u32> {
        (0..self.memory.memory_type_count).find(|&t| {
            bits & (1 << t) != 0
                && self.memory.memory_types[t as usize]
                    .property_flags
                    .contains(want)
        })
    }

    /// The shaders as the driver made them last time, from a file in `dir` named for this
    /// GPU and driver (made if there's none, or it isn't this GPU's): every pipeline made
    /// from now on starts from it, so the driver doesn't build them all again at start, or
    /// the first time a blend mode or filter is used. Saved again by
    /// [`Gpu::save_pipeline_cache`], and as the Gpu's let go. Call before anything is drawn.
    pub fn load_pipeline_cache(&mut self, dir: &std::path::Path) {
        if self.pipeline_cache != vk::PipelineCache::null()
            || std::env::var_os("KRAYUMI_NO_PIPELINE_CACHE").is_some()
        {
            return;
        }
        let props = unsafe { self.instance.get_physical_device_properties(self.physical) };
        let file = dir.join(format!(
            "pipelines-{:04x}-{:04x}-{:x}.bin",
            props.vendor_id, props.device_id, props.driver_version
        ));
        let data = std::fs::read(&file)
            .ok()
            .filter(|d| cache_is_for(d, &props));
        let info = vk::PipelineCacheCreateInfo::default();
        let info = match &data {
            Some(d) => info.initial_data(d),
            None => info,
        };
        // SAFETY: the data is a cache this device made (its header checked)
        let made = unsafe { self.device.create_pipeline_cache(&info, None) }.or_else(|_| {
            // (one it won't take after all: a fresh one)
            unsafe {
                self.device
                    .create_pipeline_cache(&vk::PipelineCacheCreateInfo::default(), None)
            }
        });
        if let Ok(c) = made {
            self.pipeline_cache = c;
            self.cache_file = Some(file);
        }
    }

    /// The shaders as the driver has made them so far saved (see
    /// [`Gpu::load_pipeline_cache`]). Quiet if it can't.
    pub fn save_pipeline_cache(&self) {
        let Some(file) = &self.cache_file else {
            return;
        };
        // SAFETY: the cache is this device's
        let Ok(data) = (unsafe { self.device.get_pipeline_cache_data(self.pipeline_cache) }) else {
            return;
        };
        if data.is_empty() {
            return;
        }
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // (whole or not at all: written aside, then put in place)
        let part = file.with_extension("bin.part");
        if std::fs::write(&part, &data).is_ok() {
            let _ = std::fs::rename(&part, file);
        }
    }

    /// Wait for the frame the GPU may still be drawing ([`Gpu::submit_frame`]), if it isn't
    /// done: before anything the GPU reads is written, or let go.
    pub fn settle(&self) -> Result<()> {
        self.sync.settle()
    }

    /// Whether the GPU is done with the last frame submitted (none: true), without waiting.
    pub fn frame_done(&self) -> Result<bool> {
        self.sync.done()
    }

    /// Record a frame's commands and submit them, without waiting for them (the last
    /// frame's are waited for first, if they're not done). `signal`: the frame's end is to
    /// be handed on ([`Gpu::frame_sync_file`]).
    pub(crate) fn submit_frame(
        &self,
        signal: bool,
        record: impl FnOnce(&ash::Device, vk::CommandBuffer),
    ) -> Result<()> {
        self.settle()?;
        let d = &self.device;
        let cmd = self.frame_cmd;
        unsafe {
            d.reset_command_buffer(cmd, vk::CommandBufferResetFlags::empty())
                .ctx("vkResetCommandBuffer")?;
            d.begin_command_buffer(
                cmd,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )
            .ctx("vkBeginCommandBuffer")?;
            record(d, cmd);
            d.end_command_buffer(cmd).ctx("vkEndCommandBuffer")?;
            let cmds = [cmd];
            #[cfg(target_os = "linux")]
            let sems: Vec<vk::Semaphore> = self
                .frame_done
                .as_ref()
                .filter(|_| signal)
                .map(|f| f.0)
                .into_iter()
                .collect();
            #[cfg(not(target_os = "linux"))]
            let sems: Vec<vk::Semaphore> = {
                let _ = signal;
                Vec::new()
            };
            d.queue_submit(
                self.queue,
                &[vk::SubmitInfo::default()
                    .command_buffers(&cmds)
                    .signal_semaphores(&sems)],
                self.sync.fence,
            )
            .ctx("vkQueueSubmit")?;
        }
        self.sync
            .busy
            .store(true, std::sync::atomic::Ordering::Release);
        Ok(())
    }

    /// Whether frames' ends can be handed to the compositor ([`Gpu::frame_sync_file`]).
    #[cfg(target_os = "linux")]
    pub(crate) fn can_hand_on(&self) -> bool {
        self.frame_done.is_some()
    }

    /// The end of the frame just submitted with `signal`, as a sync file (Linux): what the
    /// compositor waits for before it shows the frame. None: it's done already.
    #[cfg(target_os = "linux")]
    pub(crate) fn frame_sync_file(&self) -> Result<Option<std::os::fd::OwnedFd>> {
        use std::os::fd::FromRawFd;
        let Some((sem, fns)) = &self.frame_done else {
            return Err(Error::Missing("a semaphore to hand on"));
        };
        let info = vk::SemaphoreGetFdInfoKHR::default()
            .semaphore(*sem)
            .handle_type(vk::ExternalSemaphoreHandleTypeFlags::SYNC_FD);
        // SAFETY: the semaphore has a signal pending (the frame just submitted); exporting a
        // sync file takes it, leaving the semaphore free for the next frame
        let fd = unsafe { fns.get_semaphore_fd(&info) }.ctx("vkGetSemaphoreFdKHR")?;
        // (-1: signalled already, nothing to wait for)
        Ok((fd >= 0).then(|| unsafe { std::os::fd::OwnedFd::from_raw_fd(fd) }))
    }

    /// An image view the frame in flight draws through, let go once it's done.
    pub(crate) fn retire(&self, view: vk::ImageView) {
        self.sync
            .retire
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(view);
    }

    /// Record commands, run them, and wait until they're done (the frame in flight first).
    fn run(&self, record: impl FnOnce(&ash::Device, vk::CommandBuffer)) -> Result<()> {
        self.settle()?;
        let d = &self.device;
        unsafe {
            d.reset_command_buffer(self.cmd, vk::CommandBufferResetFlags::empty())
                .ctx("vkResetCommandBuffer")?;
            d.begin_command_buffer(
                self.cmd,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )
            .ctx("vkBeginCommandBuffer")?;
            record(d, self.cmd);
            d.end_command_buffer(self.cmd).ctx("vkEndCommandBuffer")?;
            let cmds = [self.cmd];
            d.queue_submit(
                self.queue,
                &[vk::SubmitInfo::default().command_buffers(&cmds)],
                self.fence,
            )
            .ctx("vkQueueSubmit")?;
            d.wait_for_fences(&[self.fence], true, 5_000_000_000)
                .ctx("vkWaitForFences")?;
            d.reset_fences(&[self.fence]).ctx("vkResetFences")?;
        }
        Ok(())
    }

    /// (layout, access, stage, queue family) → (layout, access, stage, queue family)
    fn barrier(
        d: &ash::Device,
        cmd: vk::CommandBuffer,
        image: vk::Image,
        from: (
            vk::ImageLayout,
            vk::AccessFlags,
            vk::PipelineStageFlags,
            u32,
        ),
        to: (
            vk::ImageLayout,
            vk::AccessFlags,
            vk::PipelineStageFlags,
            u32,
        ),
    ) {
        let b = vk::ImageMemoryBarrier::default()
            .src_access_mask(from.1)
            .dst_access_mask(to.1)
            .old_layout(from.0)
            .new_layout(to.0)
            .src_queue_family_index(from.3)
            .dst_queue_family_index(to.3)
            .image(image)
            .subresource_range(COLOR_RANGE);
        unsafe {
            d.cmd_pipeline_barrier(
                cmd,
                from.2,
                to.2,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[b],
            )
        };
    }

    /// Fill an image with one colour (RGBA, 0–1) and hand it to the compositor.
    pub fn clear(&self, image: &FrameImage, rgba: [f32; 4]) -> Result<()> {
        let fam = self.family;
        self.run(|d, cmd| {
            Self::barrier(
                d,
                cmd,
                image.image,
                (
                    vk::ImageLayout::UNDEFINED,
                    vk::AccessFlags::empty(),
                    vk::PipelineStageFlags::TOP_OF_PIPE,
                    vk::QUEUE_FAMILY_IGNORED,
                ),
                (
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    vk::AccessFlags::TRANSFER_WRITE,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::QUEUE_FAMILY_IGNORED,
                ),
            );
            let c = vk::ClearColorValue { float32: rgba };
            unsafe {
                d.cmd_clear_color_image(
                    cmd,
                    image.image,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &c,
                    &[COLOR_RANGE],
                )
            };
            // released to the compositor (a "foreign" queue family)
            Self::barrier(
                d,
                cmd,
                image.image,
                (
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    vk::AccessFlags::TRANSFER_WRITE,
                    vk::PipelineStageFlags::TRANSFER,
                    fam,
                ),
                (
                    image.rest,
                    vk::AccessFlags::empty(),
                    vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                    image.peer(fam),
                ),
            );
        })
    }

    /// An image's pixels, read back (BGRA, rows packed): for tests.
    pub fn read_back(&self, image: &FrameImage) -> Result<Vec<u8>> {
        let d = &self.device;
        let size = (image.width * image.height * 4) as u64;
        unsafe {
            let buf = d
                .create_buffer(
                    &vk::BufferCreateInfo::default()
                        .size(size)
                        .usage(vk::BufferUsageFlags::TRANSFER_DST),
                    None,
                )
                .ctx("vkCreateBuffer")?;
            let req = d.get_buffer_memory_requirements(buf);
            let ty = self
                .memory_type(
                    req.memory_type_bits,
                    vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
                )
                .ok_or(Error::Missing("host-visible memory"))?;
            let mem = d
                .allocate_memory(
                    &vk::MemoryAllocateInfo::default()
                        .allocation_size(req.size)
                        .memory_type_index(ty),
                    None,
                )
                .ctx("vkAllocateMemory")?;
            d.bind_buffer_memory(buf, mem, 0)
                .ctx("vkBindBufferMemory")?;
            let fam = self.family;
            self.run(|d, cmd| {
                // taken back from the compositor
                Self::barrier(
                    d,
                    cmd,
                    image.image,
                    (
                        image.rest,
                        vk::AccessFlags::empty(),
                        vk::PipelineStageFlags::TOP_OF_PIPE,
                        image.peer(fam),
                    ),
                    (
                        vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                        vk::AccessFlags::TRANSFER_READ,
                        vk::PipelineStageFlags::TRANSFER,
                        fam,
                    ),
                );
                let region = vk::BufferImageCopy::default()
                    .image_subresource(vk::ImageSubresourceLayers {
                        aspect_mask: vk::ImageAspectFlags::COLOR,
                        mip_level: 0,
                        base_array_layer: 0,
                        layer_count: 1,
                    })
                    .image_extent(vk::Extent3D {
                        width: image.width,
                        height: image.height,
                        depth: 1,
                    });
                d.cmd_copy_image_to_buffer(
                    cmd,
                    image.image,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    buf,
                    &[region],
                );
                Self::barrier(
                    d,
                    cmd,
                    image.image,
                    (
                        vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                        vk::AccessFlags::TRANSFER_READ,
                        vk::PipelineStageFlags::TRANSFER,
                        fam,
                    ),
                    (
                        image.rest,
                        vk::AccessFlags::empty(),
                        vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                        image.peer(fam),
                    ),
                );
            })?;
            let p = d
                .map_memory(mem, 0, size, vk::MemoryMapFlags::empty())
                .ctx("vkMapMemory")?;
            let out = std::slice::from_raw_parts(p as *const u8, size as usize).to_vec();
            d.unmap_memory(mem);
            d.destroy_buffer(buf, None);
            d.free_memory(mem, None);
            Ok(out)
        }
    }
}

/// Whether `data` is a pipeline cache this device made: its header (Vulkan's own: size,
/// version, vendor, device, cache UUID) matches. A driver given another's may misbehave.
fn cache_is_for(data: &[u8], props: &vk::PhysicalDeviceProperties) -> bool {
    let word = |i: usize| {
        data.get(i * 4..i * 4 + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    word(0).is_some_and(|n| n >= 32 && n as usize <= data.len())
        && word(1) == Some(1)
        && word(2) == Some(props.vendor_id)
        && word(3) == Some(props.device_id)
        && data.get(16..32) == Some(&props.pipeline_cache_uuid[..])
}

/// A semaphore frames signal, exportable as a sync file (Linux), if the driver can.
#[cfg(target_os = "linux")]
fn frame_semaphore(
    instance: &ash::Instance,
    physical: vk::PhysicalDevice,
    device: &ash::Device,
) -> Option<(vk::Semaphore, ash::khr::external_semaphore_fd::Device)> {
    if device_extensions().is_empty() || std::env::var_os("KRAYUMI_FRAMES_WAIT").is_some() {
        return None;
    }
    let has = unsafe { instance.enumerate_device_extension_properties(physical) }
        .ok()?
        .iter()
        .any(|e| e.extension_name_as_c_str() == Ok(ash::khr::external_semaphore_fd::NAME));
    if !has {
        return None;
    }
    let sync = vk::ExternalSemaphoreHandleTypeFlags::SYNC_FD;
    let mut props = vk::ExternalSemaphoreProperties::default();
    // SAFETY: a query on this instance's device
    unsafe {
        instance.get_physical_device_external_semaphore_properties(
            physical,
            &vk::PhysicalDeviceExternalSemaphoreInfo::default().handle_type(sync),
            &mut props,
        )
    };
    if !props
        .external_semaphore_features
        .contains(vk::ExternalSemaphoreFeatureFlags::EXPORTABLE)
    {
        return None;
    }
    let mut export = vk::ExportSemaphoreCreateInfo::default().handle_types(sync);
    // SAFETY: a new semaphore on this device
    let sem = unsafe {
        device.create_semaphore(
            &vk::SemaphoreCreateInfo::default().push_next(&mut export),
            None,
        )
    }
    .ok()?;
    Some((
        sem,
        ash::khr::external_semaphore_fd::Device::new(instance, device),
    ))
}

const COLOR_RANGE: vk::ImageSubresourceRange = vk::ImageSubresourceRange {
    aspect_mask: vk::ImageAspectFlags::COLOR,
    base_mip_level: 0,
    level_count: 1,
    base_array_layer: 0,
    layer_count: 1,
};

impl Drop for Gpu {
    fn drop(&mut self) {
        // SAFETY: everything made by this Gpu, destroyed once, after the GPU is idle
        self.save_pipeline_cache();
        unsafe {
            let _ = self.device.device_wait_idle();
            if self.pipeline_cache != vk::PipelineCache::null() {
                self.device
                    .destroy_pipeline_cache(self.pipeline_cache, None);
            }
            self.sync.let_go();
            self.device.destroy_fence(self.fence, None);
            self.device.destroy_fence(self.sync.fence, None);
            #[cfg(target_os = "linux")]
            if let Some((sem, _)) = &self.frame_done {
                self.device.destroy_semaphore(*sem, None);
            }
            self.device.destroy_command_pool(self.pool, None);
            self.device.destroy_device(None);
            self.instance.destroy_instance(None);
        }
    }
}

/// An image a frame is drawn into, BGRA8: off-screen (for checks, screenshots, or a
/// platform's own presentation), or the image under a [`DmabufImage`] (Linux). Drop it
/// before its Gpu.
pub struct FrameImage {
    pub(crate) device: ash::Device,
    pub(crate) image: vk::Image,
    pub(crate) memory: vk::DeviceMemory,
    pub width: u32,
    pub height: u32,
    /// handed to another queue family when drawn (the compositor's: a dmabuf), and taken
    /// back from it before drawing
    pub(crate) foreign: bool,
    /// the layout it's left in when drawn (and found in before drawing again): GENERAL,
    /// or PRESENT_SRC for a swapchain's image (Windows)
    pub(crate) rest: vk::ImageLayout,
    /// its image and memory are its own (a swapchain's images are the swapchain's)
    pub(crate) owned: bool,
    /// Linux: its dmabuf, when the compositor shows it (a frame's end goes on it, so the
    /// compositor waits for the GPU, not the window's thread)
    #[cfg(target_os = "linux")]
    pub(crate) dmabuf: Option<std::os::fd::OwnedFd>,
}

impl FrameImage {
    /// A plain image on the GPU, `width` × `height`, drawn into and read back (no one else
    /// shows it): what any platform can make.
    pub fn offscreen(gpu: &Gpu, width: u32, height: u32) -> Result<FrameImage> {
        let d = &gpu.device;
        let ici = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(vk::Format::B8G8R8A8_UNORM)
            .extent(vk::Extent3D {
                width,
                height,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(
                vk::ImageUsageFlags::TRANSFER_DST
                    | vk::ImageUsageFlags::TRANSFER_SRC
                    | vk::ImageUsageFlags::COLOR_ATTACHMENT,
            )
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED);
        let image = unsafe { d.create_image(&ici, None) }.ctx("vkCreateImage")?;
        let req = unsafe { d.get_image_memory_requirements(image) };
        let Some(ty) = gpu.memory_type(req.memory_type_bits, vk::MemoryPropertyFlags::DEVICE_LOCAL)
        else {
            unsafe { d.destroy_image(image, None) };
            return Err(Error::Missing("memory for the image"));
        };
        let memory = match unsafe {
            d.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(ty),
                None,
            )
        } {
            Ok(m) => m,
            Err(e) => {
                unsafe { d.destroy_image(image, None) };
                return Err(Error::Vk("vkAllocateMemory", e));
            }
        };
        let img = FrameImage {
            device: d.clone(),
            image,
            memory,
            width,
            height,
            foreign: false,
            rest: vk::ImageLayout::GENERAL,
            owned: true,
            #[cfg(target_os = "linux")]
            dmabuf: None,
        };
        unsafe { d.bind_image_memory(image, memory, 0) }.ctx("vkBindImageMemory")?;
        Ok(img)
    }

    /// The queue family the image is handed to after drawing (and taken back from): the
    /// compositor's for a dmabuf, else `own` (no hand-over).
    pub(crate) fn peer(&self, own: u32) -> u32 {
        if self.foreign {
            #[cfg(target_os = "linux")]
            return vk::QUEUE_FAMILY_FOREIGN_EXT;
        }
        own
    }
}

impl Drop for FrameImage {
    fn drop(&mut self) {
        // SAFETY: made by this device; the Gpu outlives its images; a frame may still be
        // drawing into it (frames aren't waited for), so the GPU's let finish first
        unsafe {
            if self.owned {
                let _ = self.device.device_wait_idle();
                self.device.destroy_image(self.image, None);
                self.device.free_memory(self.memory, None);
            }
        }
    }
}

/// The picture being drawn, kept on the GPU. Changed rectangles go up from the CPU (where
/// the brush engine paints) and each frame copies the picture into the image on screen.
pub struct Canvas {
    device: ash::Device,
    image: vk::Image,
    view: vk::ImageView,
    /// this picture, among every one made (a new one can get an old one's handles back)
    pub(crate) serial: u64,
    memory: vk::DeviceMemory,
    staging: vk::Buffer,
    staging_memory: vk::DeviceMemory,
    mapped: *mut u8,
    /// the frame that may still be copying from the staging buffer
    sync: std::sync::Arc<FrameSync>,
    pub width: u32,
    pub height: u32,
    /// rectangles written to the staging buffer, not yet copied to the image
    pending: Vec<[u32; 4]>,
    /// the image has been given its first contents
    ready: bool,
    /// the pictures given are Display P3: shown converted to sRGB ([`Canvas::set_p3`])
    p3: Option<colour::Converter>,
}

static CANVAS_SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl Canvas {
    pub fn new(gpu: &Gpu, width: u32, height: u32) -> Result<Canvas> {
        let d = &gpu.device;
        unsafe {
            let image = d
                .create_image(
                    &vk::ImageCreateInfo::default()
                        .image_type(vk::ImageType::TYPE_2D)
                        .format(vk::Format::B8G8R8A8_UNORM)
                        .extent(vk::Extent3D {
                            width,
                            height,
                            depth: 1,
                        })
                        .mip_levels(1)
                        .array_layers(1)
                        .samples(vk::SampleCountFlags::TYPE_1)
                        .tiling(vk::ImageTiling::OPTIMAL)
                        .usage(
                            vk::ImageUsageFlags::TRANSFER_DST
                                | vk::ImageUsageFlags::TRANSFER_SRC
                                | vk::ImageUsageFlags::SAMPLED,
                        )
                        .initial_layout(vk::ImageLayout::UNDEFINED),
                    None,
                )
                .ctx("vkCreateImage")?;
            let req = d.get_image_memory_requirements(image);
            let ty = gpu
                .memory_type(req.memory_type_bits, vk::MemoryPropertyFlags::DEVICE_LOCAL)
                .ok_or(Error::Missing("GPU memory for the canvas"))?;
            let memory = d
                .allocate_memory(
                    &vk::MemoryAllocateInfo::default()
                        .allocation_size(req.size)
                        .memory_type_index(ty),
                    None,
                )
                .ctx("vkAllocateMemory")?;
            d.bind_image_memory(image, memory, 0)
                .ctx("vkBindImageMemory")?;
            let view = d
                .create_image_view(
                    &vk::ImageViewCreateInfo::default()
                        .image(image)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(vk::Format::B8G8R8A8_UNORM)
                        .subresource_range(COLOR_RANGE),
                    None,
                )
                .ctx("vkCreateImageView")?;
            let size = width as u64 * height as u64 * 4;
            let staging = d
                .create_buffer(
                    &vk::BufferCreateInfo::default()
                        .size(size)
                        .usage(vk::BufferUsageFlags::TRANSFER_SRC),
                    None,
                )
                .ctx("vkCreateBuffer")?;
            let req = d.get_buffer_memory_requirements(staging);
            let ty = gpu
                .memory_type(
                    req.memory_type_bits,
                    vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
                )
                .ok_or(Error::Missing("host-visible memory"))?;
            let staging_memory = d
                .allocate_memory(
                    &vk::MemoryAllocateInfo::default()
                        .allocation_size(req.size)
                        .memory_type_index(ty),
                    None,
                )
                .ctx("vkAllocateMemory")?;
            d.bind_buffer_memory(staging, staging_memory, 0)
                .ctx("vkBindBufferMemory")?;
            let mapped = d
                .map_memory(staging_memory, 0, size, vk::MemoryMapFlags::empty())
                .ctx("vkMapMemory")? as *mut u8;
            Ok(Canvas {
                device: d.clone(),
                image,
                view,
                serial: CANVAS_SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
                memory,
                staging,
                staging_memory,
                mapped,
                sync: gpu.sync.clone(),
                width,
                height,
                pending: Vec::new(),
                ready: false,
                p3: None,
            })
        }
    }

    /// The pictures given from now on are Display P3 (`true`; shown converted to sRGB, the
    /// screen's space) or sRGB. Returns whether that changed (then upload the whole picture
    /// again).
    pub fn set_p3(&mut self, p3: bool) -> bool {
        // (on a Display P3 screen they go as they are)
        let p3 = p3 && !screen_p3();
        if self.p3.is_some() == p3 {
            return false;
        }
        self.p3 = p3.then(|| colour::Converter::new(colour::Space::DisplayP3, colour::Space::Srgb));
        true
    }

    /// Take a rectangle of `rgba` (the whole picture, straight RGBA8, `width` × `height`):
    /// it goes up with the next frame.
    pub fn upload(&mut self, rgba: &[u8], x: u32, y: u32, w: u32, h: u32) {
        let (x1, y1) = ((x + w).min(self.width), (y + h).min(self.height));
        if x >= x1 || y >= y1 {
            return;
        }
        assert_eq!(rgba.len(), (self.width * self.height * 4) as usize);
        // (the last frame may still be copying from the staging buffer)
        let _ = self.sync.settle();
        let stride = self.width as usize * 4;
        for row in y..y1 {
            let a = row as usize * stride + x as usize * 4;
            let b = row as usize * stride + x1 as usize * 4;
            // SAFETY: inside the mapped staging buffer, the same size and layout as `rgba`
            let dst = unsafe { std::slice::from_raw_parts_mut(self.mapped.add(a), b - a) };
            // RGBA → BGRA (the screen's order)
            for (d, s) in dst
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(rgba[a..b].as_chunks::<4>().0)
            {
                let [r, g, b] = match &self.p3 {
                    Some(c) => c.rgb8([s[0], s[1], s[2]]),
                    None => [s[0], s[1], s[2]],
                };
                d[0] = b;
                d[1] = g;
                d[2] = r;
                d[3] = s[3];
            }
        }
        self.pending.push([x, y, x1 - x, y1 - y]);
    }

    /// The whole picture, to start with (or after a big change).
    pub fn upload_all(&mut self, rgba: &[u8]) {
        self.pending.clear();
        self.upload(rgba, 0, 0, self.width, self.height);
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: made by this device; the Gpu outlives its canvas
        unsafe {
            let _ = self.device.device_wait_idle();
            self.device.unmap_memory(self.staging_memory);
            self.device.destroy_buffer(self.staging, None);
            self.device.free_memory(self.staging_memory, None);
            self.device.destroy_image_view(self.view, None);
            self.device.destroy_image(self.image, None);
            self.device.free_memory(self.memory, None);
        }
    }
}

impl Gpu {
    /// A frame: what changed on the canvas goes up, the canvas is copied into `frame` (the
    /// rest filled with `around`), and the frame is handed to the compositor. Returns when
    /// the GPU has finished.
    pub fn show(&self, canvas: &mut Canvas, frame: &FrameImage, around: [f32; 4]) -> Result<()> {
        let fam = self.family;
        let regions: Vec<vk::BufferImageCopy> = canvas
            .pending
            .drain(..)
            .map(|[x, y, w, h]| {
                vk::BufferImageCopy::default()
                    .buffer_offset((y as u64 * canvas.width as u64 + x as u64) * 4)
                    .buffer_row_length(canvas.width)
                    .image_subresource(COLOR_LAYERS)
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
        let was_ready = canvas.ready;
        canvas.ready = true;
        let (cw, ch) = (
            canvas.width.min(frame.width),
            canvas.height.min(frame.height),
        );
        let fills = frame.width > canvas.width || frame.height > canvas.height;
        self.run(|d, cmd| unsafe {
            // the canvas: take the changes
            let from = if was_ready {
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL
            } else {
                vk::ImageLayout::UNDEFINED
            };
            if !regions.is_empty() {
                Self::barrier(
                    d,
                    cmd,
                    canvas.image,
                    (
                        from,
                        vk::AccessFlags::TRANSFER_READ,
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
                d.cmd_copy_buffer_to_image(
                    cmd,
                    canvas.staging,
                    canvas.image,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &regions,
                );
                Self::barrier(
                    d,
                    cmd,
                    canvas.image,
                    (
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        vk::AccessFlags::TRANSFER_WRITE,
                        vk::PipelineStageFlags::TRANSFER,
                        vk::QUEUE_FAMILY_IGNORED,
                    ),
                    (
                        vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                        vk::AccessFlags::TRANSFER_READ,
                        vk::PipelineStageFlags::TRANSFER,
                        vk::QUEUE_FAMILY_IGNORED,
                    ),
                );
            }
            // the frame: back from the compositor (its old contents dropped), filled, handed back
            Self::barrier(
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
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    vk::AccessFlags::TRANSFER_WRITE,
                    vk::PipelineStageFlags::TRANSFER,
                    fam,
                ),
            );
            if fills {
                d.cmd_clear_color_image(
                    cmd,
                    frame.image,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &vk::ClearColorValue { float32: around },
                    &[COLOR_RANGE],
                );
                Self::barrier(
                    d,
                    cmd,
                    frame.image,
                    (
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        vk::AccessFlags::TRANSFER_WRITE,
                        vk::PipelineStageFlags::TRANSFER,
                        fam,
                    ),
                    (
                        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                        vk::AccessFlags::TRANSFER_WRITE,
                        vk::PipelineStageFlags::TRANSFER,
                        fam,
                    ),
                );
            }
            if was_ready || !regions.is_empty() {
                let copy = vk::ImageCopy::default()
                    .src_subresource(COLOR_LAYERS)
                    .dst_subresource(COLOR_LAYERS)
                    .extent(vk::Extent3D {
                        width: cw,
                        height: ch,
                        depth: 1,
                    });
                d.cmd_copy_image(
                    cmd,
                    canvas.image,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    frame.image,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &[copy],
                );
            }
            Self::barrier(
                d,
                cmd,
                frame.image,
                (
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    vk::AccessFlags::TRANSFER_WRITE,
                    vk::PipelineStageFlags::TRANSFER,
                    fam,
                ),
                (
                    frame.rest,
                    vk::AccessFlags::empty(),
                    vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                    frame.peer(fam),
                ),
            );
        })
    }
}

const COLOR_LAYERS: vk::ImageSubresourceLayers = vk::ImageSubresourceLayers {
    aspect_mask: vk::ImageAspectFlags::COLOR,
    mip_level: 0,
    base_array_layer: 0,
    layer_count: 1,
};
