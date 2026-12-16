//! Windows: frames shown through a Vulkan swapchain on the window's surface
//! (`VK_KHR_win32_surface`). Each frame is one of the swapchain's images: acquired (waited
//! for on the CPU, so it's free to draw into), drawn as any [`FrameImage`] (left in
//! `PRESENT_SRC` when done), and presented. Presenting in FIFO mode waits for the display's
//! refresh when the queue is full, which paces the window at the monitor's rate.

use ash::{khr, vk};

use super::{Ctx, Error, FrameImage, Gpu, Result};

/// A window's swapchain: its surface, its images, and the one being drawn.
pub struct Swapchain {
    device: ash::Device,
    queue: vk::Queue,
    surface_fns: khr::surface::Instance,
    swap_fns: khr::swapchain::Device,
    surface: vk::SurfaceKHR,
    swapchain: vk::SwapchainKHR,
    images: Vec<FrameImage>,
    /// signalled when an acquired image is free to draw into
    fence: vk::Fence,
    /// the image acquired and not yet presented
    current: Option<u32>,
    pub width: u32,
    pub height: u32,
    /// presented with tearing allowed when the GPU can't wait for the refresh (it always can
    /// in FIFO; kept for a later low-latency mode)
    mode: vk::PresentModeKHR,
    /// shown as Display P3 (#398): asked for, and what the swapchain is now
    want_p3: bool,
    pub p3: bool,
}

impl Swapchain {
    /// A swapchain for the window `hwnd` of module `hinstance`, `width` × `height` pixels.
    pub fn new(
        gpu: &Gpu,
        hinstance: isize,
        hwnd: isize,
        width: u32,
        height: u32,
    ) -> Result<Swapchain> {
        let surface_fns = khr::surface::Instance::new(&gpu._entry, &gpu.instance);
        let win32 = khr::win32_surface::Instance::new(&gpu._entry, &gpu.instance);
        // SAFETY: the window handles are live for as long as the swapchain (the window owns it)
        let surface = unsafe {
            win32.create_win32_surface(
                &vk::Win32SurfaceCreateInfoKHR::default()
                    .hinstance(hinstance)
                    .hwnd(hwnd),
                None,
            )
        }
        .ctx("vkCreateWin32SurfaceKHR")?;
        let ok = unsafe {
            surface_fns.get_physical_device_surface_support(gpu.physical, gpu.family, surface)
        }
        .ctx("vkGetPhysicalDeviceSurfaceSupportKHR")?;
        if !ok {
            unsafe { surface_fns.destroy_surface(surface, None) };
            return Err(Error::Missing(
                "presenting to the window from the GPU's queue",
            ));
        }
        let swap_fns = khr::swapchain::Device::new(&gpu.instance, &gpu.device);
        let fence = unsafe {
            gpu.device
                .create_fence(&vk::FenceCreateInfo::default(), None)
        }
        .ctx("vkCreateFence")?;
        let mut s = Swapchain {
            device: gpu.device.clone(),
            queue: gpu.queue,
            surface_fns,
            swap_fns,
            surface,
            swapchain: vk::SwapchainKHR::null(),
            images: Vec::new(),
            fence,
            current: None,
            width: 0,
            height: 0,
            mode: vk::PresentModeKHR::FIFO,
            want_p3: false,
            p3: false,
        };
        s.resize(gpu, width, height)?;
        Ok(s)
    }

    /// Make the swapchain again at `width` × `height` (the window was resized): waits for
    /// the GPU first. A size of 0 (minimised) keeps the old one.
    pub fn resize(&mut self, gpu: &Gpu, width: u32, height: u32) -> Result<()> {
        if width == 0 || height == 0 {
            return Ok(());
        }
        let d = &gpu.device;
        unsafe { d.device_wait_idle() }.ctx("vkDeviceWaitIdle")?;
        let caps = unsafe {
            self.surface_fns
                .get_physical_device_surface_capabilities(gpu.physical, self.surface)
        }
        .ctx("vkGetPhysicalDeviceSurfaceCapabilitiesKHR")?;
        let formats = unsafe {
            self.surface_fns
                .get_physical_device_surface_formats(gpu.physical, self.surface)
        }
        .ctx("vkGetPhysicalDeviceSurfaceFormatsKHR")?;
        // (the renderer draws BGRA8, as the Linux frames are; in sRGB, or Display P3 when
        // asked for and the driver has it)
        let bgra = |space: vk::ColorSpaceKHR| {
            formats
                .iter()
                .find(|f| f.format == vk::Format::B8G8R8A8_UNORM && f.color_space == space)
                .copied()
        };
        let p3 = self
            .want_p3
            .then(|| bgra(vk::ColorSpaceKHR::DISPLAY_P3_NONLINEAR_EXT))
            .flatten();
        let format = p3
            .or_else(|| bgra(vk::ColorSpaceKHR::SRGB_NONLINEAR))
            .or_else(|| {
                formats
                    .iter()
                    .find(|f| f.format == vk::Format::B8G8R8A8_UNORM)
                    .copied()
            })
            .ok_or(Error::Missing("a BGRA8 swapchain format"))?;
        // (the surface may say its size outright; otherwise the window's)
        let extent = if caps.current_extent.width != u32::MAX {
            caps.current_extent
        } else {
            vk::Extent2D {
                width: width.clamp(caps.min_image_extent.width, caps.max_image_extent.width),
                height: height.clamp(caps.min_image_extent.height, caps.max_image_extent.height),
            }
        };
        if extent.width == 0 || extent.height == 0 {
            return Ok(());
        }
        // three images where it can: one on screen, one queued, one being drawn
        let mut count = caps.min_image_count.max(3);
        if caps.max_image_count > 0 {
            count = count.min(caps.max_image_count);
        }
        let old = self.swapchain;
        let sci = vk::SwapchainCreateInfoKHR::default()
            .surface(self.surface)
            .min_image_count(count)
            .image_format(format.format)
            .image_color_space(format.color_space)
            .image_extent(extent)
            .image_array_layers(1)
            .image_usage(
                vk::ImageUsageFlags::COLOR_ATTACHMENT
                    | vk::ImageUsageFlags::TRANSFER_DST
                    | vk::ImageUsageFlags::TRANSFER_SRC,
            )
            .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
            .pre_transform(caps.current_transform)
            .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
            .present_mode(self.mode)
            .clipped(true)
            .old_swapchain(old);
        let swapchain =
            unsafe { self.swap_fns.create_swapchain(&sci, None) }.ctx("vkCreateSwapchainKHR")?;
        // (the old images go with the old swapchain: not freed by us)
        self.images.clear();
        if old != vk::SwapchainKHR::null() {
            unsafe { self.swap_fns.destroy_swapchain(old, None) };
        }
        self.swapchain = swapchain;
        let images = unsafe { self.swap_fns.get_swapchain_images(swapchain) }
            .ctx("vkGetSwapchainImagesKHR")?;
        self.images = images
            .into_iter()
            .map(|image| FrameImage {
                device: d.clone(),
                image,
                memory: vk::DeviceMemory::null(),
                width: extent.width,
                height: extent.height,
                foreign: false,
                rest: vk::ImageLayout::PRESENT_SRC_KHR,
                owned: false,
            })
            .collect();
        self.width = extent.width;
        self.height = extent.height;
        self.current = None;
        self.p3 = format.color_space == vk::ColorSpaceKHR::DISPLAY_P3_NONLINEAR_EXT;
        Ok(())
    }

    /// Whether the window's surface can be shown as Display P3 (#398).
    pub fn can_show_p3(&self, gpu: &Gpu) -> bool {
        unsafe {
            self.surface_fns
                .get_physical_device_surface_formats(gpu.physical, self.surface)
        }
        .is_ok_and(|v| {
            v.iter().any(|f| {
                f.format == vk::Format::B8G8R8A8_UNORM
                    && f.color_space == vk::ColorSpaceKHR::DISPLAY_P3_NONLINEAR_EXT
            })
        })
    }

    /// Asks for the swapchain in Display P3 (`true`) or sRGB; made again when that changes.
    /// Returns whether it's Display P3 now.
    pub fn set_p3(&mut self, gpu: &Gpu, on: bool) -> Result<bool> {
        if on != self.want_p3 {
            self.want_p3 = on;
            let (w, h) = (self.width, self.height);
            if w > 0 && h > 0 {
                self.resize(gpu, w, h)?;
            }
        }
        Ok(self.p3)
    }

    /// The next image to draw a frame into, free once this returns. None: the swapchain is
    /// out of date (the window changed size): call [`Swapchain::resize`] and try again.
    pub fn acquire(&mut self, gpu: &Gpu) -> Result<Option<&FrameImage>> {
        if let Some(i) = self.current {
            return Ok(self.images.get(i as usize));
        }
        let d = &gpu.device;
        let got = unsafe {
            self.swap_fns.acquire_next_image(
                self.swapchain,
                5_000_000_000,
                vk::Semaphore::null(),
                self.fence,
            )
        };
        let index = match got {
            Ok((i, _suboptimal)) => i,
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => return Ok(None),
            Err(e) => return Err(Error::Vk("vkAcquireNextImageKHR", e)),
        };
        unsafe {
            d.wait_for_fences(&[self.fence], true, 5_000_000_000)
                .ctx("vkWaitForFences")?;
            d.reset_fences(&[self.fence]).ctx("vkResetFences")?;
        }
        self.current = Some(index);
        Ok(self.images.get(index as usize))
    }

    /// Show the image drawn since [`Swapchain::acquire`] (its drawing already finished:
    /// the renderer waits for the GPU). False: out of date, resize before the next frame.
    pub fn present(&mut self) -> Result<bool> {
        let Some(index) = self.current.take() else {
            return Ok(true);
        };
        let swapchains = [self.swapchain];
        let indices = [index];
        let info = vk::PresentInfoKHR::default()
            .swapchains(&swapchains)
            .image_indices(&indices);
        match unsafe { self.swap_fns.queue_present(self.queue, &info) } {
            Ok(false) => Ok(true),
            // suboptimal or out of date: shown (or not), make it again
            Ok(true) | Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => Ok(false),
            Err(e) => Err(Error::Vk("vkQueuePresentKHR", e)),
        }
    }
}

impl Drop for Swapchain {
    /// Let go of it (before the window, and before its Gpu): waits for the GPU.
    fn drop(&mut self) {
        // SAFETY: made by this device and instance, destroyed once, the GPU idle
        unsafe {
            let _ = self.device.device_wait_idle();
            self.images.clear();
            self.swap_fns.destroy_swapchain(self.swapchain, None);
            self.surface_fns.destroy_surface(self.surface, None);
            self.device.destroy_fence(self.fence, None);
        }
    }
}
