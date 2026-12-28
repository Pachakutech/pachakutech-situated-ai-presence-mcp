//! Swapchain and the looking-glass draw. The Linux layer and the Mac panel
//! both present through here. The feed starts on the shared-memory upload.

use crate::actors::ingress::{DmabufFrame, DmabufPlane, IngressFrame, DRM_FORMAT_RG88};
use crate::avatar::AvatarActor;
use crate::avatar_expand::AvatarExpand;
use crate::pipeline::SplatPipeline;
use crate::socket::SocketServer;
use crate::splat_sprites::SplatSprites;
use crate::vulkan::{DmabufImportedImage, VulkanContext};
use ash::{khr, vk};
use std::os::fd::OwnedFd;
use std::time::Instant;

/// Matches `webcam_dmabuf::WEBCAM_YIELD_ACK`. The camera thread stays on Linux.
const WEBCAM_YIELD_ACK: u32 = u32::MAX;


const OVERLAY_VERT_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/overlay_quad.vert.spv"));
const OVERLAY_FRAG_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/overlay_quad.frag.spv"));

// ===========================================================================
// GPU: swapchain + looking-glass pipeline targeting the layer-shell surface
// ===========================================================================

/// Webcam buffers imported once. `current` is the index the next patch may
/// sample. `retire` holds indexes whose sampling fence has signaled and
/// that can go back to the camera. The camera thread owns the device;
/// this slot never maps a buffer. `host` is the Mac CPU image and is not
/// one of those imports.
struct WebcamSlot {
    images: Vec<DmabufImportedImage>,
    current: Option<usize>,
    retire: Vec<u32>,
    requeue: Option<std::sync::mpsc::Sender<u32>>,
    failed: bool,
    /// The capture thread asked to close the device. Imports stay until the
    /// present fence has signaled, then they are destroyed and the ack is sent.
    drop_pending: bool,
    host: Option<HostCamera>,
    /// Staging holds a new frame. `draw` copies it before the patch sample.
    host_pending: bool,
}

impl Default for WebcamSlot {
    fn default() -> Self {
        Self {
            images: Vec::new(),
            current: None,
            retire: Vec::new(),
            requeue: None,
            failed: false,
            drop_pending: false,
            host: None,
            host_pending: false,
        }
    }
}

/// Host R8G8 image of one YUYV frame. The webcam sampler reads it. The
/// first size sticks: recreating it would free an image the GPU may still
/// be sampling. A later size is skipped.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
struct HostCamera {
    image: vk::Image,
    image_mem: vk::DeviceMemory,
    view: vk::ImageView,
    staging: vk::Buffer,
    staging_mem: vk::DeviceMemory,
    staging_ptr: *mut u8,
    width: u32,
    height: u32,
    image_layout: vk::ImageLayout,
    has_frame: bool,
    announced: bool,
    mismatch_logged: bool,
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
impl HostCamera {
    fn new(vk: &VulkanContext, width: u32, height: u32) -> Result<Self, String> {
        let device = &vk.device;
        let width = width.max(1);
        let height = height.max(1);
        let image_info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(vk::Format::R8G8_UNORM)
            .extent(vk::Extent3D { width, height, depth: 1 })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED);
        let image = unsafe { device.create_image(&image_info, None) }
            .map_err(|e| format!("vkCreateImage (camera) failed: {e:?}"))?;
        let img_req = unsafe { device.get_image_memory_requirements(image) };
        let image_mem = alloc_memory(vk, img_req, vk::MemoryPropertyFlags::DEVICE_LOCAL)?;
        unsafe { device.bind_image_memory(image, image_mem, 0) }
            .map_err(|e| format!("vkBindImageMemory (camera) failed: {e:?}"))?;

        let view_info = vk::ImageViewCreateInfo::default()
            .image(image)
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(vk::Format::R8G8_UNORM)
            .subresource_range(vk::ImageSubresourceRange {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                base_mip_level: 0,
                level_count: 1,
                base_array_layer: 0,
                layer_count: 1,
            });
        let view = unsafe { device.create_image_view(&view_info, None) }
            .map_err(|e| format!("vkCreateImageView (camera) failed: {e:?}"))?;

        let staging_size = (width as vk::DeviceSize) * (height as vk::DeviceSize) * 2;
        let buf_info = vk::BufferCreateInfo::default()
            .size(staging_size)
            .usage(vk::BufferUsageFlags::TRANSFER_SRC)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let staging = unsafe { device.create_buffer(&buf_info, None) }
            .map_err(|e| format!("vkCreateBuffer (camera staging) failed: {e:?}"))?;
        let buf_req = unsafe { device.get_buffer_memory_requirements(staging) };
        let staging_mem = alloc_memory(
            vk,
            buf_req,
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        )?;
        unsafe { device.bind_buffer_memory(staging, staging_mem, 0) }
            .map_err(|e| format!("vkBindBufferMemory (camera staging) failed: {e:?}"))?;
        let staging_ptr = unsafe { device.map_memory(staging_mem, 0, staging_size, vk::MemoryMapFlags::empty()) }
            .map_err(|e| format!("vkMapMemory (camera staging) failed: {e:?}"))? as *mut u8;

        Ok(Self {
            image,
            image_mem,
            view,
            staging,
            staging_mem,
            staging_ptr,
            width,
            height,
            image_layout: vk::ImageLayout::UNDEFINED,
            has_frame: false,
            announced: false,
            mismatch_logged: false,
        })
    }

    fn write(&mut self, yuyv: &[u8]) -> Result<(), String> {
        let need = self.width as usize * self.height as usize * 2;
        if yuyv.len() != need {
            return Err(format!("camera frame is {} bytes, the upload is {need}", yuyv.len()));
        }
        unsafe { std::ptr::copy_nonoverlapping(yuyv.as_ptr(), self.staging_ptr, need) };
        Ok(())
    }

    /// UNDEFINED or SHADER_READ → TRANSFER_DST → copy → SHADER_READ.
    /// The destination stage includes compute, which is what samples YUYV.
    fn record_upload(&mut self, device: &ash::Device, cmd: vk::CommandBuffer) {
        let sub = vk::ImageSubresourceRange {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            base_mip_level: 0,
            level_count: 1,
            base_array_layer: 0,
            layer_count: 1,
        };
        let (src_stage, src_access) = if self.image_layout == vk::ImageLayout::UNDEFINED {
            (vk::PipelineStageFlags::TOP_OF_PIPE, vk::AccessFlags::empty())
        } else {
            (
                vk::PipelineStageFlags::FRAGMENT_SHADER | vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::AccessFlags::SHADER_READ,
            )
        };
        let to_dst = vk::ImageMemoryBarrier::default()
            .src_access_mask(src_access)
            .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .old_layout(self.image_layout)
            .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .image(self.image)
            .subresource_range(sub);
        unsafe {
            device.cmd_pipeline_barrier(
                cmd,
                src_stage,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[to_dst],
            );
        }
        let region = vk::BufferImageCopy::default()
            .image_subresource(vk::ImageSubresourceLayers {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                mip_level: 0,
                base_array_layer: 0,
                layer_count: 1,
            })
            .image_extent(vk::Extent3D { width: self.width, height: self.height, depth: 1 });
        unsafe {
            device.cmd_copy_buffer_to_image(
                cmd,
                self.staging,
                self.image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &[region],
            );
        }
        let to_sample = vk::ImageMemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .dst_access_mask(vk::AccessFlags::SHADER_READ)
            .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
            .image(self.image)
            .subresource_range(sub);
        unsafe {
            device.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::FRAGMENT_SHADER | vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[to_sample],
            );
        }
        self.image_layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
        self.has_frame = true;
    }

    fn destroy(&mut self, device: &ash::Device) {
        unsafe {
            device.destroy_image_view(self.view, None);
            device.destroy_image(self.image, None);
            device.free_memory(self.image_mem, None);
            device.unmap_memory(self.staging_mem);
            device.destroy_buffer(self.staging, None);
            device.free_memory(self.staging_mem, None);
        }
    }
}

/// Swapchain + looking-glass pipeline targeting the layer-shell surface.
/// The screen feed can be either SHM-based (CPU upload via staging buffer)
/// or dmabuf-based (zero-copy Vulkan import), selected at construction
/// based on whether the device supports `VK_EXT_image_drm_format_modifier`.
pub struct OverlayGpu {
    swapchain_loader: khr::swapchain::Device,
    swapchain: vk::SwapchainKHR,
    image_views: Vec<vk::ImageView>,
    format: vk::Format,
    extent: vk::Extent2D,
    /// Shared by every framebuffer. One image is in flight at a time.
    depth_image: vk::Image,
    depth_mem: vk::DeviceMemory,
    depth_view: vk::ImageView,
    render_pass: vk::RenderPass,
    framebuffers: Vec<vk::Framebuffer>,
    pipeline_layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    command_pool: vk::CommandPool,
    command_buffer: vk::CommandBuffer,
    image_available: vk::Semaphore,
    render_finished: vk::Semaphore,
    in_flight: vk::Fence,
    screen: ScreenFeedKind,
    /// When the feed switches from Shm to Dmabuf, the old Shm feed's
    /// descriptor set layout is moved here to keep it alive — the pipeline
    /// layout still references it, and Vulkan requires it to remain valid.
    _legacy_dsl: Option<vk::DescriptorSetLayout>,
    pending_update: bool,
    /// Isotropic discs for the avatar's projected range. Absent until the
    /// overlay loop attaches the pipeline's projected buffer.
    splats: Option<SplatSprites>,
    splat_base: u32,
    splat_count: u32,
    projected: Option<(vk::Buffer, vk::DeviceSize)>,
    /// Static screen-rectangle atlas sampled by the avatar discs.
    patches: crate::screen_patch::ScreenPatches,
    /// Coarse quietude grid. The CPU reads cell heats, never the picture.
    heat: crate::screen_heat::ScreenHeat,
    /// Seconds the glass streak and twinkles have been running.
    glass_time: f32,
    /// Layer top-left and the one before it, plus the output size.
    /// The crystal-ball shader uses these to find its own disc in the feed.
    lens_origin: [f32; 2],
    lens_prev: [f32; 2],
    lens_screen: [f32; 2],
    webcam: WebcamSlot,
}

/// Which screen-feeding strategy is active. Both variants expose the same
/// `descriptor_set` that `OverlayGpu` binds. The descriptor set layouts
/// are structurally identical (one COMBINED_IMAGE_SAMPLER binding), so
/// descriptor sets from either layout are compatible with the pipeline.
enum ScreenFeedKind {
    /// SHM fallback: host-visible staging buffer + sampled GPU image,
    /// re-uploaded from CPU RGBA each frame.
    Shm(ScreenFeed),
    /// One-copy dmabuf: compositor copies the frame into a client-allocated
    /// dmabuf, which is imported directly into a sampled `VkImage` via
    /// `VkImportMemoryFdInfoKHR`. One imported image per captured frame,
    /// retired after the GPU fence signals.
    Dmabuf(DmabufScreenFeed),
}

impl ScreenFeedKind {
    fn descriptor_set_layout(&self) -> vk::DescriptorSetLayout {
        match self {
            Self::Shm(f) => f.descriptor_set_layout,
            Self::Dmabuf(f) => f.descriptor_set_layout,
        }
    }

    fn descriptor_set(&self) -> vk::DescriptorSet {
        match self {
            Self::Shm(f) => f.descriptor_set,
            Self::Dmabuf(f) => f.descriptor_set,
        }
    }

    fn destroy(&mut self, vk: &VulkanContext) {
        match self {
            Self::Shm(f) => f.destroy(&vk.device),
            Self::Dmabuf(f) => f.destroy(vk),
        }
    }
}

/// Host-visible staging buffer + sampled GPU image of the last screen capture.
/// Used by the SHM fallback path.
struct ScreenFeed {
    image: vk::Image,
    image_mem: vk::DeviceMemory,
    view: vk::ImageView,
    sampler: vk::Sampler,
    staging: vk::Buffer,
    staging_mem: vk::DeviceMemory,
    staging_ptr: *mut u8,
    staging_size: vk::DeviceSize,
    width: u32,
    height: u32,
    descriptor_set_layout: vk::DescriptorSetLayout,
    descriptor_pool: vk::DescriptorPool,
    descriptor_set: vk::DescriptorSet,
    image_layout: vk::ImageLayout,
    has_frame: bool,
}

/// One-copy dmabuf screen feed. Manages a rotating pair of imported
/// `DmabufImportedImage`s: the *current* one (being sampled this frame)
/// and the *previous* one (retired after the GPU fence signals).
///
/// Lifecycle per captured frame:
/// 1. `import_frame(vk, frame)` — moves current→previous, imports the
///    new dmabuf fd into a fresh `VkImage`, updates the descriptor set.
/// 2. `record_transition(vk, cmd)` — acquires the image
///    (`GENERAL`→`SHADER_READ_ONLY_OPTIMAL`) from the compositor's queue
///    family. `UNDEFINED` would discard the texels the copy just wrote.
/// 3. After the render fence signals (next `draw`), `retire_previous`
///    destroys the old imported image.
struct DmabufScreenFeed {
    sampler: vk::Sampler,
    descriptor_set_layout: vk::DescriptorSetLayout,
    descriptor_pool: vk::DescriptorPool,
    descriptor_set: vk::DescriptorSet,
    current: Option<DmabufImportedImage>,
    previous: Option<DmabufImportedImage>,
    needs_transition: bool,
    has_frame: bool,
}

impl OverlayGpu {
    pub fn new(vk: &VulkanContext, extent: vk::Extent2D, capture: vk::Extent2D) -> Result<Self, String> {
        let surface = vk.surface.ok_or("VulkanContext has no Wayland VkSurface")?;
        let surface_loader = vk.surface_loader.as_ref().ok_or("no KHR_surface loader")?;
        let swapchain_loader = khr::swapchain::Device::new(&vk.instance, &vk.device);

        let (swapchain, format, extent, images) =
            create_swapchain(vk, &swapchain_loader, surface_loader, surface, extent, vk::SwapchainKHR::null())?;

        let image_views = create_image_views(&vk.device, format, &images)?;
        let (depth_image, depth_mem, depth_view) = create_depth(vk, extent)?;
        let render_pass = create_render_pass(&vk.device, format)?;
        let framebuffers = create_framebuffers(&vk.device, render_pass, extent, &image_views, depth_view)?;

        // Always start on SHM. The feed switches to dmabuf only when the
        // capture thread confirms the first dmabuf frame — so a failed
        // dmabuf path never causes a black screen.
        let screen = ScreenFeedKind::Shm(ScreenFeed::new(vk, capture.width.max(1), capture.height.max(1))?);
        println!("[overlay] starting on SHM screen feed (will switch to dmabuf when capture confirms)");

        let heat = crate::screen_heat::ScreenHeat::new(vk)?;
        let (pipeline_layout, pipeline) = create_quad_pipeline(
            &vk.device,
            render_pass,
            screen.descriptor_set_layout(),
            heat.lens_set_layout(),
        )?;

        let pool_info = vk::CommandPoolCreateInfo::default()
            .queue_family_index(vk.graphics_queue_family)
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
        let command_pool = unsafe { vk.device.create_command_pool(&pool_info, None) }
            .map_err(|e| format!("vkCreateCommandPool (overlay) failed: {e:?}"))?;
        let alloc = vk::CommandBufferAllocateInfo::default()
            .command_pool(command_pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);
        let command_buffer = unsafe { vk.device.allocate_command_buffers(&alloc) }
            .map_err(|e| format!("vkAllocateCommandBuffers (overlay) failed: {e:?}"))?[0];

        let semaphore_info = vk::SemaphoreCreateInfo::default();
        let image_available = unsafe { vk.device.create_semaphore(&semaphore_info, None) }
            .map_err(|e| format!("vkCreateSemaphore failed: {e:?}"))?;
        let render_finished = unsafe { vk.device.create_semaphore(&semaphore_info, None) }
            .map_err(|e| format!("vkCreateSemaphore failed: {e:?}"))?;
        let fence_info = vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);
        let in_flight = unsafe { vk.device.create_fence(&fence_info, None) }
            .map_err(|e| format!("vkCreateFence (overlay) failed: {e:?}"))?;

        Ok(Self {
            swapchain_loader,
            swapchain,
            image_views,
            format,
            extent,
            depth_image,
            depth_mem,
            depth_view,
            render_pass,
            framebuffers,
            pipeline_layout,
            pipeline,
            command_pool,
            command_buffer,
            image_available,
            render_finished,
            in_flight,
            screen,
            _legacy_dsl: None,
            pending_update: true,
            splats: None,
            splat_base: 0,
            splat_count: 0,
            projected: None,
            patches: crate::screen_patch::ScreenPatches::new(vk)?,
            heat,
            glass_time: 0.0,
            lens_origin: [0.0, 0.0],
            lens_prev: [0.0, 0.0],
            lens_screen: [0.0, 0.0],
            webcam: WebcamSlot::default(),
        })
    }

    pub fn advance_glass(&mut self, dt: f32) {
        self.glass_time = (self.glass_time + dt.max(0.0)) % 3600.0;
    }

    /// Where the crystal ball sits, for the aperture that replaces its echo.
    pub fn set_lens_place(&mut self, x: i32, y: i32, screen_w: u32, screen_h: u32) {
        let origin = [x as f32, y as f32];
        if self.lens_screen == [0.0, 0.0] {
            self.lens_prev = origin;
        } else {
            self.lens_prev = self.lens_origin;
        }
        self.lens_origin = origin;
        self.lens_screen = [screen_w.max(1) as f32, screen_h.max(1) as f32];
    }

    pub fn recreate(&mut self, vk: &VulkanContext, extent: vk::Extent2D) -> Result<(), String> {
        unsafe { vk.device.device_wait_idle() }.ok();
        if let Some(sprites) = self.splats.take() {
            sprites.destroy(&vk.device);
        }
        self.destroy_swapchain_resources(&vk.device);
        let surface = vk.surface.unwrap();
        let surface_loader = vk.surface_loader.as_ref().unwrap();
        let (swapchain, format, extent, images) = create_swapchain(
            vk,
            &self.swapchain_loader,
            surface_loader,
            surface,
            extent,
            self.swapchain,
        )?;
        unsafe { self.swapchain_loader.destroy_swapchain(self.swapchain, None) };
        self.swapchain = swapchain;
        self.format = format;
        self.extent = extent;
        self.image_views = create_image_views(&vk.device, format, &images)?;
        let (depth_image, depth_mem, depth_view) = create_depth(vk, extent)?;
        self.depth_image = depth_image;
        self.depth_mem = depth_mem;
        self.depth_view = depth_view;
        self.render_pass = create_render_pass(&vk.device, format)?;
        self.framebuffers = create_framebuffers(&vk.device, self.render_pass, extent, &self.image_views, self.depth_view)?;
        let (layout, pipeline) = create_quad_pipeline(
            &vk.device,
            self.render_pass,
            self.screen.descriptor_set_layout(),
            self.heat.lens_set_layout(),
        )?;
        unsafe {
            vk.device.destroy_pipeline(self.pipeline, None);
            vk.device.destroy_pipeline_layout(self.pipeline_layout, None);
        }
        self.pipeline_layout = layout;
        self.pipeline = pipeline;
        if let Some((buffer, bytes)) = self.projected {
            let bind = self.patches.bind();
            self.splats = Some(SplatSprites::new(&vk.device, self.render_pass, buffer, bytes, &bind)?);
        }
        Ok(())
    }

    pub fn layer_extent(&self) -> vk::Extent2D {
        self.extent
    }

    /// The graphics submit of the previous disc reads `projected`. Wait for
    /// it before the CPU clears that buffer for the next avatar tick.
    pub fn wait_for_present(&self, vk: &VulkanContext) -> Result<(), String> {
        unsafe { vk.device.wait_for_fences(&[self.in_flight], true, u64::MAX) }
            .map_err(|e| format!("overlay fence wait: {e:?}"))
    }

    pub fn attach_splats(
        &mut self,
        vk: &VulkanContext,
        buffer: vk::Buffer,
        bytes: vk::DeviceSize,
    ) -> Result<(), String> {
        if let Some(old) = self.splats.take() {
            old.destroy(&vk.device);
        }
        self.projected = Some((buffer, bytes));
        let bind = self.patches.bind();
        self.splats = Some(SplatSprites::new(&vk.device, self.render_pass, buffer, bytes, &bind)?);
        Ok(())
    }

    /// Pixel size of a capture that is actually resident, for the scheduler.
    pub fn capture_extent(&self) -> Option<(u32, u32)> {
        match &self.screen {
            ScreenFeedKind::Shm(f) if f.has_frame => Some((f.width, f.height)),
            ScreenFeedKind::Dmabuf(f) if f.has_frame => f.current.as_ref().map(|img| (img.width, img.height)),
            _ => None,
        }
    }

    fn capture_view(&self) -> Option<crate::screen_patch::CaptureView> {
        match &self.screen {
            ScreenFeedKind::Shm(f) if f.has_frame && f.image_layout == vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL => {
                Some(crate::screen_patch::CaptureView {
                    image: f.image,
                    view: f.view,
                    width: f.width,
                    height: f.height,
                    y_invert: false,
                })
            }
            ScreenFeedKind::Dmabuf(f) if f.has_frame => f.current.as_ref().map(|img| crate::screen_patch::CaptureView {
                image: img.image,
                view: img.view,
                width: img.width,
                height: img.height,
                y_invert: img.y_invert,
            }),
            _ => None,
        }
    }

    /// The host image, once a frame has been copied into it. Preferred over
    /// the dma-buf import so a CPU upload is what the shader samples.
    fn host_ready(&self) -> Option<&HostCamera> {
        self.webcam.host.as_ref().filter(|cam| cam.has_frame)
    }

    /// Pixel size of the webcam buffer the GPU may sample. None until the
    /// first dequeued frame, so the scheduler does not copy an unfilled buffer.
    pub fn webcam_extent(&self) -> Option<(u32, u32)> {
        if let Some(cam) = self.host_ready() {
            return (cam.width > 0 && cam.height > 0).then_some((cam.width, cam.height));
        }
        let index = self.webcam.current?;
        let image = self.webcam.images.get(index)?;
        (image.width > 0 && image.height > 0).then_some((image.width, image.height))
    }

    fn webcam_view(&self) -> Option<crate::screen_patch::CaptureView> {
        if let Some(cam) = self.host_ready() {
            return Some(crate::screen_patch::CaptureView {
                image: cam.image,
                view: cam.view,
                width: cam.width,
                height: cam.height,
                y_invert: false,
            });
        }
        let index = self.webcam.current?;
        let image = self.webcam.images.get(index)?;
        Some(crate::screen_patch::CaptureView {
            image: image.image,
            view: image.view,
            width: image.width,
            height: image.height,
            y_invert: false,
        })
    }

    /// Desktop, then webcam, and only the ones that have a frame. One entry
    /// means every sample comes from it. `PRESENCE_DESKTOP=0` omits the desktop.
    pub fn appearance_sources(&self) -> Vec<crate::avatar::appearance::IngressSource> {
        let mut sources = Vec::new();
        if crate::avatar::appearance::desktop_ingress_enabled() {
            if let Some((w, h)) = self.capture_extent() {
                sources.push(crate::avatar::appearance::IngressSource::desktop(w, h));
            }
        } else {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| eprintln!("[appearance] desktop ingress off — webcam only"));
        }
        if let Some((w, h)) = self.webcam_extent() {
            sources.push(crate::avatar::appearance::IngressSource::webcam(w, h));
        }
        sources
    }

    pub fn set_webcam_requeue(&mut self, tx: std::sync::mpsc::Sender<u32>) {
        self.webcam.requeue = Some(tx);
    }

    /// Import each exported fd once. On failure the imported images are
    /// dropped and the desktop keeps painting. The fds themselves close
    /// with the `DmabufFrame`s; Vulkan holds its own dup.
    pub fn adopt_webcam(
        &mut self,
        vk: &VulkanContext,
        width: u32,
        height: u32,
        stride: u32,
        fds: Vec<OwnedFd>,
    ) -> Result<(), String> {
        if self.webcam.drop_pending {
            return Err("webcam release is still closing the previous import".into());
        }
        if self.webcam.failed || !self.webcam.images.is_empty() {
            return Ok(());
        }
        if fds.is_empty() || width == 0 || height == 0 || stride < width * 2 {
            self.webcam.failed = true;
            return Err(format!(
                "webcam buffers are unusable ({width}x{height} stride {stride}, {} fds)",
                fds.len()
            ));
        }
        let mut images = Vec::with_capacity(fds.len());
        for fd in fds {
            let frame = DmabufFrame {
                width,
                height,
                drm_format: DRM_FORMAT_RG88,
                modifier: 0,
                y_invert: false,
                planes: vec![DmabufPlane { fd, stride, offset: 0, plane_index: 0 }],
            };
            match vk.import_dmabuf(&frame) {
                Ok(image) => images.push(image),
                Err(e) => {
                    for mut image in images {
                        vk.destroy_dmabuf_import(&mut image);
                    }
                    self.webcam.failed = true;
                    return Err(e);
                }
            }
        }
        let n = images.len();
        self.webcam.images = images;
        println!("[webcam] imported {n} YUYV buffers");
        Ok(())
    }

    /// Make `index` the buffer the next webcam patch samples. The previous
    /// index is retired and must not be queued again until
    /// `flush_webcam_retire`, which runs after the fence of the draw that
    /// sampled it.
    pub fn note_webcam_frame(&mut self, index: u32) -> bool {
        if self.webcam.drop_pending || self.webcam.failed {
            return false;
        }
        let index_us = index as usize;
        if index_us >= self.webcam.images.len() {
            return false;
        }
        if let Some(prev) = self.webcam.current.replace(index_us) {
            if prev != index_us {
                self.webcam.retire.push(prev as u32);
            }
        }
        true
    }

    pub fn requeue_webcam(&self, index: u32) {
        if let Some(tx) = &self.webcam.requeue {
            let _ = tx.send(index);
        }
    }

    /// The capture thread is blocked until the dma-buf imports are destroyed.
    /// Clears the current frame immediately so new patches stay on the desktop.
    /// Returns webcam jobs that were still queued, so the caller can leave
    /// those regions on the tile they already show.
    pub fn begin_webcam_yield(&mut self) -> Vec<(u32, u32)> {
        self.webcam.drop_pending = true;
        self.webcam.current = None;
        self.patches.cancel_webcam_jobs()
    }

    /// Return buffers the GPU has finished reading. Call after
    /// `wait_for_present`, before the next draw records a sample.
    /// A pending yield destroys every import and sends `WEBCAM_YIELD_ACK`
    /// instead of queueing indexes: the thread is closing the device.
    pub fn flush_webcam_retire(&mut self, vk: &VulkanContext) {
        if self.webcam.drop_pending {
            for image in &mut self.webcam.images {
                vk.destroy_dmabuf_import(image);
            }
            self.webcam.images.clear();
            self.webcam.current = None;
            self.webcam.retire.clear();
            self.webcam.drop_pending = false;
            self.webcam.failed = false;
            if let Some(tx) = &self.webcam.requeue {
                let _ = tx.send(WEBCAM_YIELD_ACK);
            }
            return;
        }
        let Some(tx) = &self.webcam.requeue else { return };
        for index in self.webcam.retire.drain(..) {
            if tx.send(index).is_err() {
                break;
            }
        }
    }

    /// Disc top-left the next heat dispatch should treat as the layer.
    pub fn set_heat_disc(&mut self, x: i32, y: i32, side: i32) {
        self.heat.set_disc(x, y, side);
    }

    pub fn set_heat_marks(&mut self, marks: [[f32; 4]; 3]) {
        self.heat.set_marks(marks);
    }

    pub fn take_heat_grid(&mut self) -> Option<crate::placement::HeatGrid> {
        self.heat.take()
    }

    /// Call just before `GlassStamp.frame` advances.
    pub fn note_heat_frame_advanced(&self) {
        self.heat.note_frame_advanced();
    }

    pub fn heat_field_slot(&self) -> std::sync::Arc<crate::screen_heat::CellFieldSlot> {
        self.heat.field_slot()
    }

    pub fn enqueue_patch(&mut self, job: crate::avatar::appearance::PatchJob) {
        self.patches.enqueue(job);
    }

    pub fn sync_appearance(&mut self, appearance: &crate::avatar::appearance::Appearance) {
        self.patches.sync(appearance);
    }

    pub fn set_splat_range(&mut self, base: u32, count: u32) {
        self.splat_base = base;
        self.splat_count = count;
    }

    /// Returns true if the GPU feed is currently using dmabuf import.
    pub fn is_dmabuf(&self) -> bool {
        matches!(self.screen, ScreenFeedKind::Dmabuf(_))
    }

    /// Switches the screen feed from SHM to dmabuf. Destroys the SHM
    /// feed's resources (image, buffer, sampler, etc.) but preserves its
    /// descriptor set layout — the pipeline layout references it, and the
    /// new DmabufScreenFeed's descriptor sets are compatible (same binding
    /// structure). Called on the main thread when the capture thread
    /// confirms the first dmabuf frame.
    pub fn switch_to_dmabuf(&mut self, vk: &VulkanContext) -> Result<(), String> {
        if self.is_dmabuf() {
            return Ok(());
        }

        // The first draw may still be sampling the SHM image.
        unsafe {
            vk.device
                .wait_for_fences(&[self.in_flight], true, u64::MAX)
                .ok();
        }

        // Take ownership of the SHM feed's descriptor set layout before
        // destroying the rest of its resources.
        let dsl = match &self.screen {
            ScreenFeedKind::Shm(f) => f.descriptor_set_layout,
            _ => unreachable!(),
        };

        // Destroy the SHM feed's resources — but NOT the dsl (we keep it).
        if let ScreenFeedKind::Shm(ref mut f) = self.screen {
            unsafe {
                vk.device.destroy_descriptor_pool(f.descriptor_pool, None);
                vk.device.destroy_sampler(f.sampler, None);
                vk.device.destroy_image_view(f.view, None);
                vk.device.destroy_image(f.image, None);
                vk.device.free_memory(f.image_mem, None);
                vk.device.unmap_memory(f.staging_mem);
                vk.device.destroy_buffer(f.staging, None);
                vk.device.free_memory(f.staging_mem, None);
            }
        }

        // Keep the old dsl alive for the pipeline layout's lifetime.
        self._legacy_dsl = Some(dsl);

        // Create the dmabuf feed.
        let feed = DmabufScreenFeed::new(vk)?;
        self.screen = ScreenFeedKind::Dmabuf(feed);
        println!("[overlay] switched screen feed from SHM to dmabuf import");
        Ok(())
    }

    /// Copy one YUYV frame into the host image the webcam shader samples.
    /// `Ok(true)` the first time bytes were stored. The Linux dma-buf path
    /// does not call this. A later size is kept off this image.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn upload_camera(
        &mut self,
        vk: &VulkanContext,
        frame: &crate::actors::ingress::camera_frame::CameraFrame,
    ) -> Result<bool, String> {
        if frame.width == 0 || frame.height == 0 {
            return Err("camera frame has no extent".into());
        }
        if self.webcam.host.is_none() {
            self.webcam.host = Some(HostCamera::new(vk, frame.width, frame.height)?);
        }
        let announce = {
            let cam = self.webcam.host.as_mut().expect("camera image");
            if cam.width != frame.width || cam.height != frame.height {
                if !cam.mismatch_logged {
                    cam.mismatch_logged = true;
                    eprintln!(
                        "[webcam] camera frame {}x{} does not match the {}x{} upload",
                        frame.width, frame.height, cam.width, cam.height
                    );
                }
                return Ok(false);
            }
            cam.write(&frame.yuyv)?;
            let announce = !cam.announced;
            cam.announced = true;
            announce
        };
        self.webcam.host_pending = true;
        Ok(announce)
    }

    /// SHM path: CPU-side RGBA8 (top-left) → staging buffer. Copied to
    /// the sampled image at the start of the next `draw`.
    pub fn upload_screen(&mut self, frame: &IngressFrame) {
        if let ScreenFeedKind::Shm(ref mut feed) = self.screen {
            feed.write_rgba(frame);
            self.pending_update = true;
        }
    }

    /// Dmabuf path: zero-copy import of a compositor-exported DMA-BUF into
    /// a sampled `VkImage`. Retires the previous imported image (after the
    /// last frame's fence has signalled). The descriptor set is updated to
    /// point to the new image view.
    pub fn import_screen(&mut self, vk: &VulkanContext, frame: &DmabufFrame) {
        if let ScreenFeedKind::Dmabuf(ref mut feed) = self.screen {
            // Retire the previous frame's imported image — the fence from
            // the last draw has already been waited on by `draw`.
            feed.retire_previous(vk);
            match feed.import_frame(vk, frame) {
                Ok(()) => self.pending_update = true,
                Err(e) => {
                    eprintln!("[overlay] dmabuf import failed, retaining last frame: {e}");
                }
            }
        }
    }

    pub fn draw(&mut self, vk: &VulkanContext, engine_frame: u64) -> Result<(), String> {
        unsafe { vk.device.wait_for_fences(&[self.in_flight], true, u64::MAX) }
            .map_err(|e| format!("overlay fence wait: {e:?}"))?;
        // The previous heat dispatch, if any, has finished. Copy the cells
        // out before this command buffer samples the desktop again.
        self.heat.collect(engine_frame);

        // The previous draw has completed. For the dmabuf path, retire
        // the old imported image now (it's safe to destroy).
        if let ScreenFeedKind::Dmabuf(ref mut feed) = self.screen {
            feed.retire_previous(vk);
        }

        let acquire = unsafe {
            self.swapchain_loader.acquire_next_image(
                self.swapchain,
                u64::MAX,
                self.image_available,
                vk::Fence::null(),
            )
        };
        let image_index = match acquire {
            Ok((idx, _)) => idx,
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => return Ok(()),
            Err(e) => return Err(format!("vkAcquireNextImageKHR failed: {e:?}")),
        };

        unsafe { vk.device.reset_fences(&[self.in_flight]) }
            .map_err(|e| format!("overlay reset fences: {e:?}"))?;
        unsafe { vk.device.reset_command_buffer(self.command_buffer, vk::CommandBufferResetFlags::empty()) }
            .map_err(|e| format!("overlay reset cmd: {e:?}"))?;

        let begin = vk::CommandBufferBeginInfo::default();
        unsafe { vk.device.begin_command_buffer(self.command_buffer, &begin) }
            .map_err(|e| format!("overlay begin cmd: {e:?}"))?;

        let new_frame = self.pending_update;
        if self.pending_update {
            match &mut self.screen {
                ScreenFeedKind::Shm(feed) => feed.record_upload(&vk.device, self.command_buffer),
                ScreenFeedKind::Dmabuf(feed) => {
                    feed.record_transition(vk, self.command_buffer);
                }
            }
            self.pending_update = false;
        }
        if new_frame {
            let captured = self.capture_view();
            if let Some(view) = captured {
                if let Err(err) = self.heat.record(&vk.device, self.command_buffer, &view) {
                    self.heat.note_failure(&err);
                }
            } else {
                // A new capture with nothing to sample. The previous field is
                // not this frame's grid.
                self.heat.invalidate_field();
            }
        }

        // Projection compute already finished (its fence was waited). Host
        // writes of the patch table and the projected discs become visible
        // to the vertex and fragment shaders.
        let splat_barrier = vk::MemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::SHADER_WRITE | vk::AccessFlags::HOST_WRITE)
            .dst_access_mask(vk::AccessFlags::SHADER_READ);
        unsafe {
            vk.device.cmd_pipeline_barrier(
                self.command_buffer,
                vk::PipelineStageFlags::COMPUTE_SHADER | vk::PipelineStageFlags::HOST,
                vk::PipelineStageFlags::VERTEX_SHADER | vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::DependencyFlags::empty(),
                &[splat_barrier],
                &[],
                &[],
            );
        }

        if self.webcam.host_pending {
            if let Some(cam) = self.webcam.host.as_mut() {
                cam.record_upload(&vk.device, self.command_buffer);
            }
            self.webcam.host_pending = false;
        }

        let desktop = self.capture_view();
        let webcam_foreign = self.host_ready().is_none();
        let webcam = self.webcam_view();
        self.patches.record(
            &vk.device,
            self.command_buffer,
            desktop.as_ref(),
            webcam.as_ref(),
            vk.dmabuf_src_queue_family,
            vk.graphics_queue_family,
            webcam_foreign,
        );

        let clears = [
            vk::ClearValue { color: vk::ClearColorValue { float32: [0.0, 0.0, 0.0, 0.0] } },
            vk::ClearValue { depth_stencil: vk::ClearDepthStencilValue { depth: 1.0, stencil: 0 } },
        ];
        let render_area = vk::Rect2D { offset: vk::Offset2D { x: 0, y: 0 }, extent: self.extent };
        let rp_begin = vk::RenderPassBeginInfo::default()
            .render_pass(self.render_pass)
            .framebuffer(self.framebuffers[image_index as usize])
            .render_area(render_area)
            .clear_values(&clears);
        unsafe {
            vk.device.cmd_begin_render_pass(
                self.command_buffer,
                &rp_begin,
                vk::SubpassContents::INLINE,
            );
            let viewport = vk::Viewport {
                x: 0.0,
                y: 0.0,
                width: self.extent.width as f32,
                height: self.extent.height as f32,
                min_depth: 0.0,
                max_depth: 1.0,
            };
            vk.device.cmd_set_viewport(self.command_buffer, 0, &[viewport]);
            vk.device.cmd_set_scissor(self.command_buffer, 0, &[render_area]);
            // The avatar occupies the layer. The screen quad is the previous
            // looking-glass disc and is drawn only while no avatar splats
            // are bound.
            if self.splat_count > 0 {
                if let Some(sprites) = &self.splats {
                    sprites.record(
                        &vk.device,
                        self.command_buffer,
                        self.extent,
                        self.splat_base,
                        self.splat_count,
                        self.patches.show_bake(),
                        self.glass_time,
                    );
                }
            } else {
                vk.device.cmd_bind_pipeline(
                    self.command_buffer,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.pipeline,
                );
                let sets = [self.screen.descriptor_set(), self.heat.lens_set()];
                vk.device.cmd_bind_descriptor_sets(
                    self.command_buffer,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.pipeline_layout,
                    0,
                    &sets,
                    &[],
                );
                let y_invert = match &self.screen {
                    ScreenFeedKind::Dmabuf(feed) => feed
                        .current
                        .as_ref()
                        .map(|img| img.y_invert)
                        .unwrap_or(false),
                    ScreenFeedKind::Shm(_) => false,
                };
                let pc = [
                    self.extent.width as f32,
                    self.extent.height as f32,
                    if y_invert { 1.0 } else { 0.0 },
                    self.glass_time,
                    self.lens_origin[0],
                    self.lens_origin[1],
                    self.lens_prev[0],
                    self.lens_prev[1],
                    self.lens_screen[0],
                    self.lens_screen[1],
                ];
                vk.device.cmd_push_constants(
                    self.command_buffer,
                    self.pipeline_layout,
                    vk::ShaderStageFlags::FRAGMENT,
                    0,
                    std::slice::from_raw_parts(pc.as_ptr() as *const u8, std::mem::size_of_val(&pc)),
                );
                vk.device.cmd_draw(self.command_buffer, 3, 1, 0, 0);
            }
            vk.device.cmd_end_render_pass(self.command_buffer);
        }
        unsafe { vk.device.end_command_buffer(self.command_buffer) }
            .map_err(|e| format!("overlay end cmd: {e:?}"))?;

        let wait = [self.image_available];
        let wait_stages = [vk::PipelineStageFlags::TRANSFER | vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];
        let cmds = [self.command_buffer];
        let signal = [self.render_finished];
        let submit = vk::SubmitInfo::default()
            .wait_semaphores(&wait)
            .wait_dst_stage_mask(&wait_stages)
            .command_buffers(&cmds)
            .signal_semaphores(&signal);
        unsafe { vk.device.queue_submit(vk.graphics_queue, &[submit], self.in_flight) }
            .map_err(|e| format!("overlay queue_submit: {e:?}"))?;

        let swapchains = [self.swapchain];
        let indices = [image_index];
        let present = vk::PresentInfoKHR::default()
            .wait_semaphores(&signal)
            .swapchains(&swapchains)
            .image_indices(&indices);
        match unsafe { self.swapchain_loader.queue_present(vk.graphics_queue, &present) } {
            Ok(_) | Err(vk::Result::ERROR_OUT_OF_DATE_KHR) | Err(vk::Result::SUBOPTIMAL_KHR) => Ok(()),
            Err(e) => Err(format!("vkQueuePresentKHR failed: {e:?}")),
        }
    }

    fn destroy_swapchain_resources(&mut self, device: &ash::Device) {
        unsafe {
            for fb in self.framebuffers.drain(..) {
                device.destroy_framebuffer(fb, None);
            }
            for view in self.image_views.drain(..) {
                device.destroy_image_view(view, None);
            }
            device.destroy_image_view(self.depth_view, None);
            device.destroy_image(self.depth_image, None);
            device.free_memory(self.depth_mem, None);
            device.destroy_render_pass(self.render_pass, None);
        }
    }

    pub fn destroy(&mut self, vk: &VulkanContext) {
        unsafe {
            let _ = vk.device.device_wait_idle();
            if let Some(sprites) = self.splats.take() {
                sprites.destroy(&vk.device);
            }
            self.patches.destroy(&vk.device);
            self.heat.destroy(&vk.device);
            if let Some(cam) = self.webcam.host.as_mut() {
                cam.destroy(&vk.device);
            }
            self.webcam.host = None;
            for image in &mut self.webcam.images {
                vk.destroy_dmabuf_import(image);
            }
            self.webcam.images.clear();
            self.destroy_swapchain_resources(&vk.device);
            vk.device.destroy_pipeline(self.pipeline, None);
            vk.device.destroy_pipeline_layout(self.pipeline_layout, None);
            self.screen.destroy(vk);
            if let Some(dsl) = self._legacy_dsl.take() {
                vk.device.destroy_descriptor_set_layout(dsl, None);
            }
            vk.device.destroy_command_pool(self.command_pool, None);
            vk.device.destroy_semaphore(self.image_available, None);
            vk.device.destroy_semaphore(self.render_finished, None);
            vk.device.destroy_fence(self.in_flight, None);
            self.swapchain_loader.destroy_swapchain(self.swapchain, None);
        }
    }
}

// ---------------------------------------------------------------------------
// DmabufScreenFeed implementation
// ---------------------------------------------------------------------------

impl DmabufScreenFeed {
    fn new(vk: &VulkanContext) -> Result<Self, String> {
        let device = &vk.device;

        let sampler_info = vk::SamplerCreateInfo::default()
            .mag_filter(vk::Filter::LINEAR)
            .min_filter(vk::Filter::LINEAR)
            .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE);
        let sampler = unsafe { device.create_sampler(&sampler_info, None) }
            .map_err(|e| format!("vkCreateSampler (dmabuf) failed: {e:?}"))?;

        let binding = vk::DescriptorSetLayoutBinding::default()
            .binding(0)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::FRAGMENT);
        let dsl_info = vk::DescriptorSetLayoutCreateInfo::default()
            .bindings(std::slice::from_ref(&binding));
        let descriptor_set_layout = unsafe { device.create_descriptor_set_layout(&dsl_info, None) }
            .map_err(|e| format!("vkCreateDescriptorSetLayout (dmabuf) failed: {e:?}"))?;

        let pool_size = vk::DescriptorPoolSize::default()
            .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .descriptor_count(1);
        let pool_info = vk::DescriptorPoolCreateInfo::default()
            .max_sets(1)
            .pool_sizes(std::slice::from_ref(&pool_size));
        let descriptor_pool = unsafe { device.create_descriptor_pool(&pool_info, None) }
            .map_err(|e| format!("vkCreateDescriptorPool (dmabuf) failed: {e:?}"))?;

        let alloc = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(descriptor_pool)
            .set_layouts(std::slice::from_ref(&descriptor_set_layout));
        let descriptor_set = unsafe { device.allocate_descriptor_sets(&alloc) }
            .map_err(|e| format!("vkAllocateDescriptorSets (dmabuf) failed: {e:?}"))?[0];

        Ok(Self {
            sampler,
            descriptor_set_layout,
            descriptor_pool,
            descriptor_set,
            current: None,
            previous: None,
            needs_transition: false,
            has_frame: false,
        })
    }

    /// Imports a compositor-exported dmabuf into a fresh `VkImage`, updates
    /// the descriptor set to point at the new image view, and marks that a
    /// layout transition is needed before the next draw.
    ///
    /// The previous current image (if any) is moved to `previous` for
    /// retirement after the next GPU fence.
    fn import_frame(&mut self, vk: &VulkanContext, frame: &DmabufFrame) -> Result<(), String> {
        let imported = vk.import_dmabuf(frame)?;

        // Move current → previous (will be retired after the next fence).
        self.previous = self.current.take();
        self.current = Some(imported);

        // Update the descriptor set to sample the new image view.
        let image_info = vk::DescriptorImageInfo::default()
            .sampler(self.sampler)
            .image_view(self.current.as_ref().unwrap().view)
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
        let write = vk::WriteDescriptorSet::default()
            .dst_set(self.descriptor_set)
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .image_info(std::slice::from_ref(&image_info));
        unsafe { vk.device.update_descriptor_sets(&[write], &[]) };

        self.needs_transition = true;
        self.has_frame = true;
        Ok(())
    }

    /// Records the image layout transition barrier for the current imported
    /// image. Called once before the render pass, in the same command
    /// buffer as the draw.
    fn record_transition(&mut self, vk: &VulkanContext, cmd: vk::CommandBuffer) {
        if !self.needs_transition {
            return;
        }
        if let Some(ref imported) = self.current {
            VulkanContext::record_dmabuf_transition(
                &vk.device,
                cmd,
                imported.image,
                vk.dmabuf_src_queue_family,
                vk.graphics_queue_family,
            );
        }
        self.needs_transition = false;
    }

    /// Destroys the previous imported image. Safe to call after the GPU
    /// fence from the last draw has signalled (i.e. at the start of
    /// `draw` or `import_frame`).
    fn retire_previous(&mut self, vk: &VulkanContext) {
        if let Some(mut prev) = self.previous.take() {
            vk.destroy_dmabuf_import(&mut prev);
        }
    }

    fn destroy(&mut self, vk: &VulkanContext) {
        // Destroy both current and previous imported images.
        if let Some(mut img) = self.current.take() {
            vk.destroy_dmabuf_import(&mut img);
        }
        if let Some(mut img) = self.previous.take() {
            vk.destroy_dmabuf_import(&mut img);
        }
        unsafe {
            vk.device.destroy_descriptor_pool(self.descriptor_pool, None);
            vk.device.destroy_descriptor_set_layout(self.descriptor_set_layout, None);
            vk.device.destroy_sampler(self.sampler, None);
        }
    }
}

// ---------------------------------------------------------------------------
// ScreenFeed (SHM fallback) implementation — unchanged from the original
// ---------------------------------------------------------------------------

impl ScreenFeed {
    fn new(vk: &VulkanContext, width: u32, height: u32) -> Result<Self, String> {
        let device = &vk.device;
        let width = width.max(1);
        let height = height.max(1);
        let image_info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(vk::Format::R8G8B8A8_UNORM)
            .extent(vk::Extent3D { width, height, depth: 1 })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED);
        let image = unsafe { device.create_image(&image_info, None) }
            .map_err(|e| format!("vkCreateImage (screen) failed: {e:?}"))?;
        let img_req = unsafe { device.get_image_memory_requirements(image) };
        let img_mem = alloc_memory(vk, img_req, vk::MemoryPropertyFlags::DEVICE_LOCAL)?;
        unsafe { device.bind_image_memory(image, img_mem, 0) }
            .map_err(|e| format!("vkBindImageMemory (screen) failed: {e:?}"))?;

        let view_info = vk::ImageViewCreateInfo::default()
            .image(image)
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(vk::Format::R8G8B8A8_UNORM)
            .subresource_range(vk::ImageSubresourceRange {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                base_mip_level: 0,
                level_count: 1,
                base_array_layer: 0,
                layer_count: 1,
            });
        let view = unsafe { device.create_image_view(&view_info, None) }
            .map_err(|e| format!("vkCreateImageView (screen) failed: {e:?}"))?;

        let sampler_info = vk::SamplerCreateInfo::default()
            .mag_filter(vk::Filter::LINEAR)
            .min_filter(vk::Filter::LINEAR)
            .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE);
        let sampler = unsafe { device.create_sampler(&sampler_info, None) }
            .map_err(|e| format!("vkCreateSampler failed: {e:?}"))?;

        let staging_size = (width as vk::DeviceSize) * (height as vk::DeviceSize) * 4;
        let buf_info = vk::BufferCreateInfo::default()
            .size(staging_size)
            .usage(vk::BufferUsageFlags::TRANSFER_SRC)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let staging = unsafe { device.create_buffer(&buf_info, None) }
            .map_err(|e| format!("vkCreateBuffer (screen staging) failed: {e:?}"))?;
        let buf_req = unsafe { device.get_buffer_memory_requirements(staging) };
        let staging_mem = alloc_memory(
            vk,
            buf_req,
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        )?;
        unsafe { device.bind_buffer_memory(staging, staging_mem, 0) }
            .map_err(|e| format!("vkBindBufferMemory (screen staging) failed: {e:?}"))?;
        let staging_ptr = unsafe {
            device.map_memory(staging_mem, 0, staging_size, vk::MemoryMapFlags::empty())
        }
        .map_err(|e| format!("vkMapMemory (screen staging) failed: {e:?}"))? as *mut u8;

        let binding = vk::DescriptorSetLayoutBinding::default()
            .binding(0)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::FRAGMENT);
        let dsl_info = vk::DescriptorSetLayoutCreateInfo::default().bindings(std::slice::from_ref(&binding));
        let descriptor_set_layout = unsafe { device.create_descriptor_set_layout(&dsl_info, None) }
            .map_err(|e| format!("vkCreateDescriptorSetLayout (screen) failed: {e:?}"))?;
        let pool_size = vk::DescriptorPoolSize::default()
            .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .descriptor_count(1);
        let pool_info = vk::DescriptorPoolCreateInfo::default()
            .max_sets(1)
            .pool_sizes(std::slice::from_ref(&pool_size));
        let descriptor_pool = unsafe { device.create_descriptor_pool(&pool_info, None) }
            .map_err(|e| format!("vkCreateDescriptorPool (screen) failed: {e:?}"))?;
        let alloc = vk::DescriptorSetAllocateInfo::default()
            .descriptor_pool(descriptor_pool)
            .set_layouts(std::slice::from_ref(&descriptor_set_layout));
        let descriptor_set = unsafe { device.allocate_descriptor_sets(&alloc) }
            .map_err(|e| format!("vkAllocateDescriptorSets (screen) failed: {e:?}"))?[0];

        let image_info = vk::DescriptorImageInfo::default()
            .sampler(sampler)
            .image_view(view)
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
        let write = vk::WriteDescriptorSet::default()
            .dst_set(descriptor_set)
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .image_info(std::slice::from_ref(&image_info));
        unsafe { device.update_descriptor_sets(&[write], &[]) };

        // Seed staging with opaque dark so the first draw isn't garbage.
        unsafe { std::ptr::write_bytes(staging_ptr, 20, staging_size as usize) };

        Ok(Self {
            image,
            image_mem: img_mem,
            view,
            sampler,
            staging,
            staging_mem,
            staging_ptr,
            staging_size,
            width,
            height,
            descriptor_set_layout,
            descriptor_pool,
            descriptor_set,
            image_layout: vk::ImageLayout::UNDEFINED,
            has_frame: false,
        })
    }

    fn write_rgba(&mut self, frame: &IngressFrame) {
        let w = self.width.min(frame.width) as usize;
        let h = self.height.min(frame.height) as usize;
        let src_stride = frame.width as usize * 4;
        let dst_stride = self.width as usize * 4;
        unsafe {
            for y in 0..h {
                let src = frame.rgba.as_ptr().add(y * src_stride);
                let dst = self.staging_ptr.add(y * dst_stride);
                std::ptr::copy_nonoverlapping(src, dst, w * 4);
            }
        }
        self.has_frame = true;
    }

    fn record_upload(&mut self, device: &ash::Device, cmd: vk::CommandBuffer) {
        let sub = vk::ImageSubresourceRange {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            base_mip_level: 0,
            level_count: 1,
            base_array_layer: 0,
            layer_count: 1,
        };
        let to_dst = vk::ImageMemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::empty())
            .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .old_layout(self.image_layout)
            .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .image(self.image)
            .subresource_range(sub);
        unsafe {
            device.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::TOP_OF_PIPE,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[to_dst],
            );
        }
        let region = vk::BufferImageCopy::default()
            .image_subresource(vk::ImageSubresourceLayers {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                mip_level: 0,
                base_array_layer: 0,
                layer_count: 1,
            })
            .image_extent(vk::Extent3D { width: self.width, height: self.height, depth: 1 });
        unsafe {
            device.cmd_copy_buffer_to_image(
                cmd,
                self.staging,
                self.image,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                &[region],
            );
        }
        let to_sample = vk::ImageMemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .dst_access_mask(vk::AccessFlags::SHADER_READ)
            .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
            .image(self.image)
            .subresource_range(sub);
        unsafe {
            device.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::FRAGMENT_SHADER | vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[to_sample],
            );
        }
        self.image_layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
    }

    fn destroy(&mut self, device: &ash::Device) {
        unsafe {
            device.destroy_descriptor_pool(self.descriptor_pool, None);
            device.destroy_descriptor_set_layout(self.descriptor_set_layout, None);
            device.destroy_sampler(self.sampler, None);
            device.destroy_image_view(self.view, None);
            device.destroy_image(self.image, None);
            device.free_memory(self.image_mem, None);
            device.unmap_memory(self.staging_mem);
            device.destroy_buffer(self.staging, None);
            device.free_memory(self.staging_mem, None);
        }
    }
}

fn alloc_memory(
    vk: &VulkanContext,
    req: vk::MemoryRequirements,
    flags: vk::MemoryPropertyFlags,
) -> Result<vk::DeviceMemory, String> {
    let props = unsafe { vk.instance.get_physical_device_memory_properties(vk.physical_device) };
    let mut type_index = None;
    for i in 0..props.memory_type_count {
        if req.memory_type_bits & (1 << i) != 0
            && props.memory_types[i as usize].property_flags.contains(flags)
        {
            type_index = Some(i);
            break;
        }
    }
    let memory_type_index = type_index.ok_or("no matching memory type for screen feed")?;
    let alloc = vk::MemoryAllocateInfo::default()
        .allocation_size(req.size)
        .memory_type_index(memory_type_index);
    unsafe { vk.device.allocate_memory(&alloc, None) }
        .map_err(|e| format!("vkAllocateMemory (screen) failed: {e:?}"))
}

fn create_swapchain(
    vk: &VulkanContext,
    swapchain_loader: &khr::swapchain::Device,
    surface_loader: &khr::surface::Instance,
    surface: vk::SurfaceKHR,
    requested: vk::Extent2D,
    old: vk::SwapchainKHR,
) -> Result<(vk::SwapchainKHR, vk::Format, vk::Extent2D, Vec<vk::Image>), String> {
    let caps = unsafe { surface_loader.get_physical_device_surface_capabilities(vk.physical_device, surface) }
        .map_err(|e| format!("vkGetPhysicalDeviceSurfaceCapabilitiesKHR: {e:?}"))?;
    let formats = unsafe { surface_loader.get_physical_device_surface_formats(vk.physical_device, surface) }
        .map_err(|e| format!("vkGetPhysicalDeviceSurfaceFormatsKHR: {e:?}"))?;
    let format = formats
        .iter()
        .find(|f| {
            f.format == vk::Format::B8G8R8A8_UNORM && f.color_space == vk::ColorSpaceKHR::SRGB_NONLINEAR
        })
        .copied()
        .or_else(|| formats.first().copied())
        .ok_or("surface has no formats")?;

    let mut extent = requested;
    extent.width = extent.width.clamp(caps.min_image_extent.width, caps.max_image_extent.width);
    extent.height = extent.height.clamp(caps.min_image_extent.height, caps.max_image_extent.height);
    if caps.current_extent.width != u32::MAX {
        extent = caps.current_extent;
    }

    let mut image_count = caps.min_image_count.max(2);
    if caps.max_image_count > 0 {
        image_count = image_count.min(caps.max_image_count);
    }

    let alpha = if caps.supported_composite_alpha.contains(vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED) {
        vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED
    } else if caps.supported_composite_alpha.contains(vk::CompositeAlphaFlagsKHR::POST_MULTIPLIED) {
        vk::CompositeAlphaFlagsKHR::POST_MULTIPLIED
    } else if caps.supported_composite_alpha.contains(vk::CompositeAlphaFlagsKHR::INHERIT) {
        vk::CompositeAlphaFlagsKHR::INHERIT
    } else {
        vk::CompositeAlphaFlagsKHR::OPAQUE
    };

    let info = vk::SwapchainCreateInfoKHR::default()
        .surface(surface)
        .min_image_count(image_count)
        .image_format(format.format)
        .image_color_space(format.color_space)
        .image_extent(extent)
        .image_array_layers(1)
        .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
        .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
        .pre_transform(caps.current_transform)
        .composite_alpha(alpha)
        .present_mode(vk::PresentModeKHR::FIFO)
        .clipped(true)
        .old_swapchain(old);

    let swapchain = unsafe { swapchain_loader.create_swapchain(&info, None) }
        .map_err(|e| format!("vkCreateSwapchainKHR failed: {e:?}"))?;
    let images = unsafe { swapchain_loader.get_swapchain_images(swapchain) }
        .map_err(|e| format!("vkGetSwapchainImagesKHR failed: {e:?}"))?;
    println!(
        "[overlay] swapchain {}x{} format={:?} composite_alpha={:?} images={}",
        extent.width, extent.height, format.format, alpha, images.len()
    );
    Ok((swapchain, format.format, extent, images))
}

fn create_image_views(
    device: &ash::Device,
    format: vk::Format,
    images: &[vk::Image],
) -> Result<Vec<vk::ImageView>, String> {
    images
        .iter()
        .map(|&image| {
            let info = vk::ImageViewCreateInfo::default()
                .image(image)
                .view_type(vk::ImageViewType::TYPE_2D)
                .format(format)
                .subresource_range(vk::ImageSubresourceRange {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    base_mip_level: 0,
                    level_count: 1,
                    base_array_layer: 0,
                    layer_count: 1,
                });
            unsafe { device.create_image_view(&info, None) }
                .map_err(|e| format!("vkCreateImageView (overlay) failed: {e:?}"))
        })
        .collect()
}

fn create_depth(
    vk: &VulkanContext,
    extent: vk::Extent2D,
) -> Result<(vk::Image, vk::DeviceMemory, vk::ImageView), String> {
    let device = &vk.device;
    let image_info = vk::ImageCreateInfo::default()
        .image_type(vk::ImageType::TYPE_2D)
        .format(vk::Format::D32_SFLOAT)
        .extent(vk::Extent3D { width: extent.width.max(1), height: extent.height.max(1), depth: 1 })
        .mip_levels(1)
        .array_layers(1)
        .samples(vk::SampleCountFlags::TYPE_1)
        .tiling(vk::ImageTiling::OPTIMAL)
        .usage(vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT)
        .sharing_mode(vk::SharingMode::EXCLUSIVE)
        .initial_layout(vk::ImageLayout::UNDEFINED);
    let image = unsafe { device.create_image(&image_info, None) }
        .map_err(|e| format!("vkCreateImage (depth) failed: {e:?}"))?;
    let req = unsafe { device.get_image_memory_requirements(image) };
    let mem = alloc_memory(vk, req, vk::MemoryPropertyFlags::DEVICE_LOCAL)?;
    unsafe { device.bind_image_memory(image, mem, 0) }
        .map_err(|e| format!("vkBindImageMemory (depth) failed: {e:?}"))?;
    let view_info = vk::ImageViewCreateInfo::default()
        .image(image)
        .view_type(vk::ImageViewType::TYPE_2D)
        .format(vk::Format::D32_SFLOAT)
        .subresource_range(vk::ImageSubresourceRange {
            aspect_mask: vk::ImageAspectFlags::DEPTH,
            base_mip_level: 0,
            level_count: 1,
            base_array_layer: 0,
            layer_count: 1,
        });
    let view = unsafe { device.create_image_view(&view_info, None) }
        .map_err(|e| format!("vkCreateImageView (depth) failed: {e:?}"))?;
    Ok((image, mem, view))
}

fn create_render_pass(device: &ash::Device, format: vk::Format) -> Result<vk::RenderPass, String> {
    let color = vk::AttachmentDescription::default()
        .format(format)
        .samples(vk::SampleCountFlags::TYPE_1)
        .load_op(vk::AttachmentLoadOp::CLEAR)
        .store_op(vk::AttachmentStoreOp::STORE)
        .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
        .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .final_layout(vk::ImageLayout::PRESENT_SRC_KHR);
    let depth = vk::AttachmentDescription::default()
        .format(vk::Format::D32_SFLOAT)
        .samples(vk::SampleCountFlags::TYPE_1)
        .load_op(vk::AttachmentLoadOp::CLEAR)
        .store_op(vk::AttachmentStoreOp::DONT_CARE)
        .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
        .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .final_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);
    let attachments = [color, depth];
    let color_ref = vk::AttachmentReference {
        attachment: 0,
        layout: vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
    };
    let depth_ref = vk::AttachmentReference {
        attachment: 1,
        layout: vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
    };
    let subpass = vk::SubpassDescription::default()
        .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
        .color_attachments(std::slice::from_ref(&color_ref))
        .depth_stencil_attachment(&depth_ref);
    let dependency = vk::SubpassDependency::default()
        .src_subpass(vk::SUBPASS_EXTERNAL)
        .dst_subpass(0)
        .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS)
        .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS)
        .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE);
    let info = vk::RenderPassCreateInfo::default()
        .attachments(&attachments)
        .subpasses(std::slice::from_ref(&subpass))
        .dependencies(std::slice::from_ref(&dependency));
    unsafe { device.create_render_pass(&info, None) }
        .map_err(|e| format!("vkCreateRenderPass (overlay) failed: {e:?}"))
}

fn create_framebuffers(
    device: &ash::Device,
    render_pass: vk::RenderPass,
    extent: vk::Extent2D,
    views: &[vk::ImageView],
    depth: vk::ImageView,
) -> Result<Vec<vk::Framebuffer>, String> {
    views
        .iter()
        .map(|&view| {
            let attachments = [view, depth];
            let info = vk::FramebufferCreateInfo::default()
                .render_pass(render_pass)
                .attachments(&attachments)
                .width(extent.width)
                .height(extent.height)
                .layers(1);
            unsafe { device.create_framebuffer(&info, None) }
                .map_err(|e| format!("vkCreateFramebuffer failed: {e:?}"))
        })
        .collect()
}

fn create_quad_pipeline(
    device: &ash::Device,
    render_pass: vk::RenderPass,
    descriptor_set_layout: vk::DescriptorSetLayout,
    heat_set_layout: vk::DescriptorSetLayout,
) -> Result<(vk::PipelineLayout, vk::Pipeline), String> {
    let vert = create_shader_module(device, OVERLAY_VERT_SPV)?;
    let frag = create_shader_module(device, OVERLAY_FRAG_SPV)?;
    let vert_stage = vk::PipelineShaderStageCreateInfo::default()
        .stage(vk::ShaderStageFlags::VERTEX)
        .module(vert)
        .name(c"main");
    let frag_stage = vk::PipelineShaderStageCreateInfo::default()
        .stage(vk::ShaderStageFlags::FRAGMENT)
        .module(frag)
        .name(c"main");
    let stages = [vert_stage, frag_stage];

    let vertex_input = vk::PipelineVertexInputStateCreateInfo::default();
    let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
        .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
    let viewport = vk::PipelineViewportStateCreateInfo::default()
        .viewport_count(1)
        .scissor_count(1);
    let raster = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(vk::CullModeFlags::NONE)
        .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
        .line_width(1.0);
    let msaa = vk::PipelineMultisampleStateCreateInfo::default()
        .rasterization_samples(vk::SampleCountFlags::TYPE_1);
    // The crystal ball is the only draw while the figure is absent. It does
    // not take part in the body's depth test.
    let depth_state = vk::PipelineDepthStencilStateCreateInfo::default()
        .depth_test_enable(false)
        .depth_write_enable(false)
        .depth_compare_op(vk::CompareOp::ALWAYS);
    let blend_attach = vk::PipelineColorBlendAttachmentState::default()
        .blend_enable(true)
        .src_color_blend_factor(vk::BlendFactor::ONE)
        .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
        .color_blend_op(vk::BlendOp::ADD)
        .src_alpha_blend_factor(vk::BlendFactor::ONE)
        .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
        .alpha_blend_op(vk::BlendOp::ADD)
        .color_write_mask(vk::ColorComponentFlags::RGBA);
    let blend = vk::PipelineColorBlendStateCreateInfo::default()
        .attachments(std::slice::from_ref(&blend_attach));
    let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);

    let push = vk::PushConstantRange::default()
        .stage_flags(vk::ShaderStageFlags::FRAGMENT)
        .offset(0)
        .size(40);
    let set_layouts = [descriptor_set_layout, heat_set_layout];
    let layout_info = vk::PipelineLayoutCreateInfo::default()
        .set_layouts(&set_layouts)
        .push_constant_ranges(std::slice::from_ref(&push));
    let pipeline_layout = unsafe { device.create_pipeline_layout(&layout_info, None) }
        .map_err(|e| format!("vkCreatePipelineLayout (overlay) failed: {e:?}"))?;

    let create = vk::GraphicsPipelineCreateInfo::default()
        .stages(&stages)
        .vertex_input_state(&vertex_input)
        .input_assembly_state(&input_assembly)
        .viewport_state(&viewport)
        .rasterization_state(&raster)
        .multisample_state(&msaa)
        .depth_stencil_state(&depth_state)
        .color_blend_state(&blend)
        .dynamic_state(&dynamic)
        .layout(pipeline_layout)
        .render_pass(render_pass)
        .subpass(0);
    let pipelines = unsafe { device.create_graphics_pipelines(vk::PipelineCache::null(), &[create], None) }
        .map_err(|(_, e)| format!("vkCreateGraphicsPipelines (overlay) failed: {e:?}"))?;

    unsafe {
        device.destroy_shader_module(vert, None);
        device.destroy_shader_module(frag, None);
    }
    Ok((pipeline_layout, pipelines[0]))
}

fn create_shader_module(device: &ash::Device, bytes: &[u8]) -> Result<vk::ShaderModule, String> {
    let code = ash::util::read_spv(&mut std::io::Cursor::new(bytes))
        .map_err(|e| format!("overlay SPIR-V malformed: {e}"))?;
    let info = vk::ShaderModuleCreateInfo::default().code(&code);
    unsafe { device.create_shader_module(&info, None) }
        .map_err(|e| format!("vkCreateShaderModule (overlay) failed: {e:?}"))
}

/// One avatar step: pose, deform, project. Fails the process the first time
/// the layer camera leaves the cloud with fewer than 1000 live discs.
pub(crate) fn tick_avatar(
    avatar: &mut Option<AvatarActor>,
    pipeline: &SplatPipeline,
    mut expand: Option<&mut AvatarExpand>,
    gpu: &mut OverlayGpu,
    vk: &VulkanContext,
    server: &mut SocketServer,
    stage_hub: &crate::stage::StageHub,
    dt: f32,
    frame: &mut u32,
    projection_checked: &mut bool,
    figure: (f32, f32),
    screen: (f32, f32),
) -> Result<(), String> {
    gpu.wait_for_present(vk)?;
    gpu.flush_webcam_retire(vk);
    let base = pipeline.avatar_slot_base();
    let commands = server.take_avatar_commands();
    let Some(avatar) = avatar.as_mut() else {
        if !commands.is_empty() {
            eprintln!("[avatar] {} avatar command(s) ignored: no avatar body loaded", commands.len());
        }
        gpu.set_splat_range(base, 0);
        return Ok(());
    };
    for cmd in commands {
        avatar.apply_command(cmd);
    }
    gpu.advance_glass(dt);
    if !avatar.visible {
        // Idle substrate: no avatar splats bound, so draw() shows the hyperbubble disc.
        gpu.set_splat_range(base, 0);
        return Ok(());
    }
    let started = Instant::now();
    avatar.advance(dt);
    if let Some(face) = avatar.speech.take_stage_face() {
        stage_hub.offer_face(face.into());
    }
    if avatar.take_speech_ended() {
        if let Some(id) = avatar.bound_presence.clone() {
            server.conceal_speech_interest(&id);
        }
    }
    if !avatar.demo_motion {
        let highlight = avatar
            .bound_presence
            .as_deref()
            .and_then(|id| server.visible_interest(id));
        avatar.steer(dt, highlight, figure, screen);
    }
    let extent = gpu.layer_extent();
    if extent.width != crate::placement::DISC_PX as u32
        || extent.height != crate::placement::DISC_PX as u32
    {
        // The compositor has not handed back the presence-sized layer yet.
        // One blank frame beats drawing the sit into the smaller glass.
        gpu.set_splat_range(base, 0);
        return Ok(());
    }
    let sources = gpu.appearance_sources();
    if let Some(job) = avatar.appearance.tick(dt, &sources) {
        gpu.enqueue_patch(job);
    }
    gpu.sync_appearance(&avatar.appearance);
    let count = avatar.splat_count() as u32;
    let room = pipeline.capacity().saturating_sub(base);
    let n = count.min(room);
    let mut gpu_expand = false;
    if let Some(ex) = expand.as_mut() {
        if ex.is_live() {
            avatar.prepare_skin();
            match ex.record(avatar.skin_matrices(), avatar.morph_weights(), base, n, 1, *frame) {
                Ok(()) => gpu_expand = true,
                Err(e) => {
                    eprintln!("[avatar] gpu expand stopped, CPU path: {e}");
                    ex.set_live(false);
                }
            }
        }
    }
    if !gpu_expand {
        avatar.evaluate();
    }
    pipeline.clear_projected(base, count);
    let extent = gpu.layer_extent();
    pipeline.set_projection_uniforms(AvatarActor::layer_camera(
        extent.width as f32,
        extent.height as f32,
        *frame,
    ));
    let mut uploaded = if gpu_expand {
        n
    } else {
        avatar.upload(pipeline, base, 1, *frame)
    };
    if gpu_expand {
        let cb = expand.as_ref().map(|ex| ex.command_buffer());
        pipeline.tick_with(*frame, 600, cb)?;
    } else {
        pipeline.tick(*frame, 600)?;
    }
    if !*projection_checked {
        let mut live = pipeline.count_projected_discs(base, uploaded);
        if live < 1000 && gpu_expand {
            eprintln!(
                "[avatar] gpu expand projected {live} discs, falling back to the CPU path. {}",
                pipeline.debug_projection_range(base, uploaded)
            );
            if let Some(ex) = expand.as_mut() {
                ex.set_live(false);
            }
            avatar.evaluate();
            pipeline.clear_projected(base, count);
            uploaded = avatar.upload(pipeline, base, 1, *frame);
            pipeline.tick(*frame, 600)?;
            live = pipeline.count_projected_discs(base, uploaded);
        }
        if live < 1000 {
            return Err(format!(
                "avatar projection wrote {live} live discs (need at least 1000). {}",
                pipeline.debug_projection_range(base, uploaded)
            ));
        }
        println!(
            "[avatar] {live} discs in the layer ({:.1} ms tick)",
            started.elapsed().as_secs_f32() * 1000.0
        );
        *projection_checked = true;
    }
    gpu.set_splat_range(base, uploaded);
    *frame = frame.saturating_add(1);
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn webcam_yield_ack_matches_the_camera_thread() {
    assert_eq!(WEBCAM_YIELD_ACK, crate::actors::ingress::webcam_dmabuf::WEBCAM_YIELD_ACK);
}
