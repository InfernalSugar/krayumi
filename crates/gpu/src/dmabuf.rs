//! Linux: images the compositor shows as they are. Each is a dmabuf (one plane, BGRA8,
//! tiled with a DRM format modifier both sides support), drawn into as a [`FrameImage`] and
//! handed to the compositor's queue family after.

use std::ffi::CStr;
use std::os::fd::{FromRawFd, OwnedFd};

use ash::{ext, khr, vk};

use super::{Ctx, Error, FrameImage, Gpu, Result};

/// The device extensions needed to hand images to the compositor.
pub(crate) const DEVICE_EXTENSIONS: &[&CStr] = &[
    khr::external_memory_fd::NAME,
    ext::external_memory_dma_buf::NAME,
    ext::image_drm_format_modifier::NAME,
    ext::queue_family_foreign::NAME,
    ext::physical_device_drm::NAME,
];

/// The GPU's DRM render node (major, minor), to match against the compositor's device.
pub(crate) fn render_node(
    instance: &ash::Instance,
    physical: vk::PhysicalDevice,
) -> Option<(i64, i64)> {
    let mut drm = vk::PhysicalDeviceDrmPropertiesEXT::default();
    let mut p2 = vk::PhysicalDeviceProperties2::default().push_next(&mut drm);
    unsafe { instance.get_physical_device_properties2(physical, &mut p2) };
    (drm.has_render != 0).then_some((drm.render_major, drm.render_minor))
}

impl Gpu {
    /// The DRM format modifiers this GPU can render BGRA8 into and export, single-plane
    /// (most compositors take those everywhere).
    pub fn modifiers(&self) -> Vec<u64> {
        let mut list = vk::DrmFormatModifierPropertiesListEXT::default();
        let mut fp = vk::FormatProperties2::default().push_next(&mut list);
        unsafe {
            self.instance.get_physical_device_format_properties2(
                self.physical,
                vk::Format::B8G8R8A8_UNORM,
                &mut fp,
            )
        };
        let mut mods = vec![
            vk::DrmFormatModifierPropertiesEXT::default();
            list.drm_format_modifier_count as usize
        ];
        let mut list = vk::DrmFormatModifierPropertiesListEXT::default()
            .drm_format_modifier_properties(&mut mods);
        let mut fp = vk::FormatProperties2::default().push_next(&mut list);
        unsafe {
            self.instance.get_physical_device_format_properties2(
                self.physical,
                vk::Format::B8G8R8A8_UNORM,
                &mut fp,
            )
        };
        let need = vk::FormatFeatureFlags::TRANSFER_DST | vk::FormatFeatureFlags::COLOR_ATTACHMENT;
        mods.iter()
            .filter(|m| {
                m.drm_format_modifier_plane_count == 1
                    && m.drm_format_modifier_tiling_features.contains(need)
            })
            .map(|m| m.drm_format_modifier)
            .collect()
    }
}

/// An image in GPU memory the compositor can show as it is: a dmabuf with a DRM format
/// modifier, one plane, BGRA8 (DRM's ARGB8888 / XRGB8888). Drop it before its Gpu.
pub struct DmabufImage {
    img: FrameImage,
    /// the modifier the driver chose, from those offered
    pub modifier: u64,
    /// the plane's offset and row stride in the dmabuf, in bytes
    pub offset: u32,
    pub stride: u32,
}

impl DmabufImage {
    /// A new image, its tiling one of `allowed` (the compositor's modifiers; empty: any of
    /// the GPU's).
    pub fn new(gpu: &Gpu, width: u32, height: u32, allowed: &[u64]) -> Result<DmabufImage> {
        let mut mods = gpu.modifiers();
        if !allowed.is_empty() {
            mods.retain(|m| allowed.contains(m));
        }
        if mods.is_empty() {
            return Err(Error::Missing(
                "a DRM format modifier the GPU and the compositor share",
            ));
        }
        let d = &gpu.device;
        let mut list =
            vk::ImageDrmFormatModifierListCreateInfoEXT::default().drm_format_modifiers(&mods);
        let mut ext = vk::ExternalMemoryImageCreateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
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
            .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
            .usage(
                vk::ImageUsageFlags::TRANSFER_DST
                    | vk::ImageUsageFlags::TRANSFER_SRC
                    | vk::ImageUsageFlags::COLOR_ATTACHMENT,
            )
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .push_next(&mut ext)
            .push_next(&mut list);
        let image = unsafe { d.create_image(&ici, None) }.ctx("vkCreateImage")?;
        let req = unsafe { d.get_image_memory_requirements(image) };
        let Some(ty) = gpu
            .memory_type(req.memory_type_bits, vk::MemoryPropertyFlags::DEVICE_LOCAL)
            .or_else(|| gpu.memory_type(req.memory_type_bits, vk::MemoryPropertyFlags::empty()))
        else {
            unsafe { d.destroy_image(image, None) };
            return Err(Error::Missing("memory for the image"));
        };
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
        let mut export = vk::ExportMemoryAllocateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
        let mai = vk::MemoryAllocateInfo::default()
            .allocation_size(req.size)
            .memory_type_index(ty)
            .push_next(&mut export)
            .push_next(&mut dedicated);
        let memory = match unsafe { d.allocate_memory(&mai, None) } {
            Ok(m) => m,
            Err(e) => {
                unsafe { d.destroy_image(image, None) };
                return Err(Error::Vk("vkAllocateMemory", e));
            }
        };
        // from here, dropping `img` frees both
        let mut img = DmabufImage {
            img: FrameImage {
                device: d.clone(),
                image,
                memory,
                width,
                height,
                foreign: true,
                rest: vk::ImageLayout::GENERAL,
                owned: true,
                dmabuf: None,
            },
            modifier: 0,
            offset: 0,
            stride: 0,
        };
        unsafe { d.bind_image_memory(image, memory, 0) }.ctx("vkBindImageMemory")?;
        let mut mp = vk::ImageDrmFormatModifierPropertiesEXT::default();
        unsafe {
            gpu.modifier_fns
                .get_image_drm_format_modifier_properties(image, &mut mp)
        }
        .ctx("vkGetImageDrmFormatModifierPropertiesEXT")?;
        let layout = unsafe {
            d.get_image_subresource_layout(
                image,
                vk::ImageSubresource {
                    aspect_mask: vk::ImageAspectFlags::MEMORY_PLANE_0_EXT,
                    mip_level: 0,
                    array_layer: 0,
                },
            )
        };
        img.modifier = mp.drm_format_modifier;
        img.offset = layout.offset as u32;
        img.stride = layout.row_pitch as u32;
        // (kept: each frame's end is put on it, for the compositor to wait for)
        img.img.dmabuf = img.export(gpu).ok();
        Ok(img)
    }

    /// A dmabuf descriptor for the image's memory, to give the compositor.
    pub fn export(&self, gpu: &Gpu) -> Result<OwnedFd> {
        let info = vk::MemoryGetFdInfoKHR::default()
            .memory(self.memory)
            .handle_type(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
        let fd = unsafe { gpu.memory_fd.get_memory_fd(&info) }.ctx("vkGetMemoryFdKHR")?;
        // SAFETY: a new descriptor, ours to own
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }
}

impl std::ops::Deref for DmabufImage {
    type Target = FrameImage;
    fn deref(&self) -> &FrameImage {
        &self.img
    }
}

/// DRM's fourcc for BGRA8 in memory (little-endian ARGB8888), without and with alpha.
pub const DRM_FORMAT_XRGB8888: u32 = u32::from_le_bytes(*b"XR24");
pub const DRM_FORMAT_ARGB8888: u32 = u32::from_le_bytes(*b"AR24");

/// `DMA_BUF_IOCTL_IMPORT_SYNC_FILE`: a fence put on a dmabuf (Linux 6.0 and later).
const DMA_BUF_IOCTL_IMPORT_SYNC_FILE: libc::c_ulong = 0x4008_6203;
/// `DMA_BUF_SYNC_WRITE`: the fence is a writer's (the compositor waits for it to read).
const DMA_BUF_SYNC_WRITE: u32 = 2;

#[repr(C)]
struct ImportSyncFile {
    flags: u32,
    fd: i32,
}

/// The fence `sync` (a sync file) put on dmabuf `buf`, as a writer's: whoever reads the
/// dmabuf next (the compositor) waits for it. False: the kernel can't.
pub(crate) fn put_fence(buf: &std::os::fd::OwnedFd, sync: &std::os::fd::OwnedFd) -> bool {
    use std::os::fd::AsRawFd;
    let mut arg = ImportSyncFile {
        flags: DMA_BUF_SYNC_WRITE,
        fd: sync.as_raw_fd(),
    };
    // SAFETY: both descriptors are live; the argument is the kernel's struct
    unsafe {
        libc::ioctl(
            buf.as_raw_fd(),
            DMA_BUF_IOCTL_IMPORT_SYNC_FILE as _,
            &mut arg as *mut ImportSyncFile,
        ) == 0
    }
}
