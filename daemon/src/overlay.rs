//! Present vs ingress are split:
//! - **Present:** a *movable* disc-sized layer-shell surface (compositor
//!   damage is the bubble, not the output). Empty input, exclusive_zone=-1.
//! - **Ingress:** when the Vulkan device supports dmabuf import
//!   (`VK_EXT_image_drm_format_modifier` + `VK_KHR_external_memory_fd` +
//!   `VK_EXT_external_memory_dma_buf`), the compositor copies frames into
//!   a client-allocated dmabuf via `wlr-screencopy` (one GPU-to-GPU copy,
//!   no CPU readback). Vulkan imports the dmabuf directly into a sampled
//!   `VkImage`.
//!   When dmabuf is unavailable, falls back to the SHM screencopy path
//!   (a reused memfd of the full output at ≤10 fps, overlay parked
//!   off-screen for the copy).
//!   1080p RGBA is ~8MiB overwritten in place — the OOM was new shm +
//!   60fps fullscreen *present*, not "the GPU cannot sample 1080p".
//!
//! A highlight is not this surface. While a box is visible, `sync_marks`
//! adds one small layer-shell surface on the Top layer, under this Overlay
//! disc, and removes it when the mark fades. The disc extent stays the disc.
//!
//! **Always starts on SHM.** The GPU feed switches to dmabuf only when the
//! capture thread confirms the first dmabuf frame — so a failed dmabuf path
//! (no `zwp_linux_dmabuf_v1`, no GBM, etc.) never causes a black screen.

use crate::actors::ingress::screen_dmabuf::DmabufScreenSource;
use crate::highlight::{aim_heat_rects, expand_paint_rect, paint_mark, rects_share_a_pixel, to_pixels, MarkColor, UvBox};
use crate::task::{TintMark, TintSample};
use crate::actors::ingress::screen_wlr::WlrScreenSource;
use crate::actors::ingress::webcam_dmabuf::{self, WebcamMsg, WEBCAM_YIELD_ACK};
use crate::actors::ingress::{DmabufFrame, DmabufPlane, FrameSource, IngressFrame, DRM_FORMAT_RG88};
use crate::avatar::AvatarActor;
use crate::avatar_expand::AvatarExpand;
use crate::pipeline::SplatPipeline;
use crate::socket::SocketServer;
use crate::splat_sprites::SplatSprites;
use crate::vulkan::{DmabufImportedImage, VulkanContext};
use ash::{khr, vk};
use std::io;
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use wayland_client::protocol::{
    wl_buffer, wl_compositor, wl_output, wl_pointer, wl_region, wl_registry, wl_shm, wl_shm_pool, wl_surface,
};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1, zwlr_layer_surface_v1,
};
use wayland_client::protocol::wl_seat;
use wayland_protocols::ext::idle_notify::v1::client::{
    ext_idle_notification_v1, ext_idle_notifier_v1,
};
use wayland_protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1, zwlr_screencopy_manager_v1,
};

mod arrow_surface;
mod row_surface;

const OVERLAY_VERT_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/overlay_quad.vert.spv"));
const OVERLAY_FRAG_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/overlay_quad.frag.spv"));

/// Observing bubble. A presence grows the layer to `placement::DISC_PX`.
const OBSERVE_PX: u32 = crate::placement::OBSERVE_PX as u32;
/// Capture/present ceiling. The OOM was a 16ms fullscreen copy+present spin.
const CAPTURE_INTERVAL: Duration = Duration::from_millis(100);
/// Highlight repaint. Same ceiling: a mark is not a 60 fps present.
const MARK_INTERVAL: Duration = Duration::from_millis(100);
/// Avatar deform → project. Independent of the 10 fps capture.
const AVATAR_TICK: Duration = Duration::from_millis(33);
/// Observed, not acted on. Mere idle does not park the layer. The screensaver,
/// the lock, and sleep do — Omarchy's screensaver is a normal window, and this
/// layer is above windows, so it has to leave when that window is actually up.
const IDLE_HIDE_MS: u32 = 120_000;

pub struct Overlay {
    conn: Connection,
    event_queue: EventQueue<OverlayState>,
    state: OverlayState,
    /// One memfd reused for every full-output copy — never a new shm per frame.
    /// Only used by the SHM fallback path.
    cap_fd: Option<std::os::fd::OwnedFd>,
    cap_fd_size: usize,
    /// Top-left of the disc in output pixels. Placement writes this.
    bubble_x: i32,
    bubble_y: i32,
    /// Live edge. The bubble is `OBSERVE_PX`. A presence adopts `DISC_PX`.
    side: u32,
    born: Instant,
    mark_seq: u32,
    mark_error_logged: bool,
}

pub struct OverlayState {
    compositor: Option<wl_compositor::WlCompositor>,
    layer_shell: Option<zwlr_layer_shell_v1::ZwlrLayerShellV1>,
    surface: Option<wl_surface::WlSurface>,
    layer_surface: Option<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1>,
    output: Option<wl_output::WlOutput>,
    shm: Option<wl_shm::WlShm>,
    screencopy: Option<zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1>,
    capture_spec: Option<(u32, u32, u32, wl_shm::Format)>,
    capture_dmabuf: bool,
    capture_done: bool,
    capture_ready: bool,
    capture_failed: bool,
    capture_y_invert: bool,
    output_width: u32,
    output_height: u32,
    seat: Option<wl_seat::WlSeat>,
    pointer: Option<wl_pointer::WlPointer>,
    /// Mark under the pointer. Absent when the pointer is on the disc or off every mark.
    pointer_on: Option<PointerOn>,
    /// Stamped during dispatch, drained by the frame loop.
    tint_samples: Vec<TintSample>,
    idle_notifier: Option<ext_idle_notifier_v1::ExtIdleNotifierV1>,
    idle: bool,
    width: u32,
    height: u32,
    configured: bool,
    closed: bool,
    dirty: bool,
    /// Highlight layers. Their configure must not write `width` or `dirty`.
    marks: Vec<Mark>,
    /// The hover row. Its input region is the squares, in `row_surface`.
    row: Option<row_surface::RowSlot>,
    row_input: Vec<crate::control_row::RowInput>,
    on_row: bool,
    /// Document arrows. Their input region is the bubble, in `arrow_surface`.
    arrow_back: Option<arrow_surface::BubbleSlot>,
    arrow_forward: Option<arrow_surface::BubbleSlot>,
    arrow_input: Vec<crate::document_arrows::ArrowInput>,
    on_arrow: bool,
    pointer_xy: (f64, f64),
    pointer_origin: (i32, i32),
    row_shift: u8,
}

struct PointerOn {
    id: String,
    generation: u64,
}

/// One ephemeral highlight. The layer is Top, under the Overlay disc.
/// `key` is the Wayland user data, so a configure here is not the disc's.
struct Mark {
    id: String,
    key: String,
    generation: u64,
    color: MarkColor,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    surface: Option<wl_surface::WlSurface>,
    layer: Option<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1>,
    pool: Option<wl_shm_pool::WlShmPool>,
    buffer: Option<wl_buffer::WlBuffer>,
    map: Option<ShmMap>,
    fd: Option<OwnedFd>,
    stride: i32,
    configured: bool,
    configured_w: u32,
    configured_h: u32,
    buf_w: i32,
    buf_h: i32,
    free: bool,
    last_paint: Option<Instant>,
    dying: bool,
}

/// Writable MAP_SHARED view of a mark's memfd. The overlay thread is the only writer.
struct ShmMap {
    ptr: *mut libc::c_void,
    len: usize,
}

impl ShmMap {
    fn writable(fd: &OwnedFd, len: usize) -> Result<Self, String> {
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd.as_raw_fd(),
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            return Err(format!("highlight mmap failed: {}", std::io::Error::last_os_error()));
        }
        Ok(Self { ptr, len })
    }

    fn bytes(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.ptr.cast::<u8>(), self.len) }
    }
}

impl Drop for ShmMap {
    fn drop(&mut self) {
        unsafe {
            libc::munmap(self.ptr, self.len);
        }
    }
}

/// The mark's hit target is its rectangle. The disc stays an empty region.
fn set_mark_input(
    compositor: &wl_compositor::WlCompositor,
    qh: &QueueHandle<OverlayState>,
    surface: &wl_surface::WlSurface,
    w: i32,
    h: i32,
) {
    let region = compositor.create_region(qh, ());
    region.add(0, 0, w.max(1), h.max(1));
    surface.set_input_region(Some(&region));
    let opaque = compositor.create_region(qh, ());
    surface.set_opaque_region(Some(&opaque));
    region.destroy();
    opaque.destroy();
}

impl Overlay {
    pub fn connect() -> Result<Self, String> {
        let conn = Connection::connect_to_env()
            .map_err(|e| format!("no Wayland compositor (WAYLAND_DISPLAY?): {e}"))?;
        let mut event_queue = conn.new_event_queue();
        let qh = event_queue.handle();
        let display = conn.display();
        let _registry = display.get_registry(&qh, ());

        let mut state = OverlayState {
            compositor: None,
            layer_shell: None,
            surface: None,
            layer_surface: None,
            output: None,
            shm: None,
            screencopy: None,
            capture_spec: None,
            capture_dmabuf: false,
            capture_done: false,
            capture_ready: false,
            capture_failed: false,
            capture_y_invert: false,
            output_width: 0,
            output_height: 0,
            seat: None,
            pointer: None,
            pointer_on: None,
            tint_samples: Vec::new(),
            idle_notifier: None,
            idle: false,
            width: 0,
            height: 0,
            configured: false,
            closed: false,
            dirty: false,
            marks: Vec::new(),
            row: None,
            row_input: Vec::new(),
            on_row: false,
            arrow_back: None,
            arrow_forward: None,
            arrow_input: Vec::new(),
            on_arrow: false,
            pointer_xy: (0.0, 0.0),
            pointer_origin: (0, 0),
            row_shift: 0,
        };
        event_queue
            .roundtrip(&mut state)
            .map_err(|e| format!("wayland registry roundtrip: {e}"))?;
        // Output mode arrives as a follow-up event.
        event_queue
            .roundtrip(&mut state)
            .map_err(|e| format!("wayland output roundtrip: {e}"))?;
        if state.output_width == 0 || state.output_height == 0 {
            state.output_width = 1920;
            state.output_height = 1080;
        }

        let compositor = state
            .compositor
            .clone()
            .ok_or("compositor did not advertise wl_compositor")?;
        let layer_shell = state
            .layer_shell
            .clone()
            .ok_or("compositor did not advertise zwlr_layer_shell_v1 (need Hyprland / a wlr compositor)")?;

        let surface = compositor.create_surface(&qh, ());
        // Empty region: no input (pass-through) and no opaque pixels
        // (compositor alpha-blends the whole surface).
        let region = compositor.create_region(&qh, ());
        surface.set_input_region(Some(&region));
        surface.set_opaque_region(Some(&region));

        if let (Some(notifier), Some(seat)) = (state.idle_notifier.clone(), state.seat.clone()) {
            let _notification = notifier.get_idle_notification(IDLE_HIDE_MS, &seat, &qh, ());
            // Kept alive by the server as long as we don't destroy it; Dispatch
            // on OverlayState receives idled/resumed.
            std::mem::forget(_notification);
        }

        let layer_surface = layer_shell.get_layer_surface(
            &surface,
            state.output.as_ref(),
            zwlr_layer_shell_v1::Layer::Overlay,
            "pachakutech-presence".into(),
            &qh,
            (),
        );
        // Disc-sized, not fullscreen. Top|Left + margins to center.
        layer_surface.set_anchor(zwlr_layer_surface_v1::Anchor::Top | zwlr_layer_surface_v1::Anchor::Left);
        layer_surface.set_exclusive_zone(-1);
        layer_surface.set_keyboard_interactivity(
            zwlr_layer_surface_v1::KeyboardInteractivity::None,
        );
        layer_surface.set_size(OBSERVE_PX, OBSERVE_PX);
        let (ml, mt) = center_margins(state.output_width, state.output_height, OBSERVE_PX);
        layer_surface.set_margin(mt, 0, 0, ml);
        surface.commit();

        state.surface = Some(surface);
        state.layer_surface = Some(layer_surface);

        // Block until the compositor tells us our size. First commit must
        // have no buffer; configure comes back, then we may attach Vulkan.
        for _ in 0..16 {
            event_queue
                .roundtrip(&mut state)
                .map_err(|e| format!("wayland configure roundtrip: {e}"))?;
            if state.configured && state.width > 0 && state.height > 0 {
                break;
            }
        }
        if !state.configured || state.width == 0 || state.height == 0 {
            return Err(
                "layer-shell never configured a non-zero size — compositor refused the overlay"
                    .into(),
            );
        }

        println!(
            "[overlay] layer-shell {}x{} on {}x{} exclusive_zone=-1 input=pass-through",
            state.width, state.height, state.output_width, state.output_height
        );

        let (bx, by) = disc_origin(state.output_width, state.output_height, OBSERVE_PX);
        Ok(Self {
            conn,
            event_queue,
            state,
            cap_fd: None,
            cap_fd_size: 0,
            bubble_x: bx,
            bubble_y: by,
            side: OBSERVE_PX,
            born: Instant::now(),
            mark_seq: 0,
            mark_error_logged: false,
        })
    }

    pub fn display_ptr(&self) -> *mut vk::wl_display {
        self.conn.backend().display_ptr() as *mut vk::wl_display
    }

    pub fn surface_ptr(&self) -> Result<*mut vk::wl_surface, String> {
        let surface = self.state.surface.as_ref().ok_or("overlay has no wl_surface")?;
        let ptr = surface.id().as_ptr();
        if ptr.is_null() {
            return Err("wl_surface proxy was destroyed".into());
        }
        Ok(ptr as *mut vk::wl_surface)
    }

    pub fn extent(&self) -> vk::Extent2D {
        vk::Extent2D { width: self.state.width, height: self.state.height }
    }

    pub fn capture_extent(&self) -> vk::Extent2D {
        vk::Extent2D {
            width: self.state.output_width.max(1),
            height: self.state.output_height.max(1),
        }
    }

    pub fn bubble_pos(&self) -> (i32, i32) {
        (self.bubble_x, self.bubble_y)
    }

    pub fn side(&self) -> u32 {
        self.side
    }

    /// Commit a new square. `x` and `y` are the top-left already shifted so
    /// the center stays put. The swapchain follows the configure that answers.
    pub fn apply_side(&mut self, side: u32, x: i32, y: i32) {
        self.side = side;
        let max_x = self.state.output_width.saturating_sub(side) as i32;
        let max_y = self.state.output_height.saturating_sub(side) as i32;
        self.bubble_x = x.clamp(0, max_x.max(0));
        self.bubble_y = y.clamp(0, max_y.max(0));
        if let Some(ls) = &self.state.layer_surface {
            ls.set_size(side, side);
            ls.set_margin(self.bubble_y, 0, 0, self.bubble_x);
            if let Some(s) = &self.state.surface {
                s.commit();
            }
        }
        eprintln!(
            "[overlay] layer {side}x{side} at {},{}",
            self.bubble_x, self.bubble_y
        );
    }

    pub fn output_size(&self) -> (u32, u32) {
        (self.state.output_width, self.state.output_height)
    }

    /// Seat idle. The heatmap stops while this is set. It does not park the layer.
    pub fn is_idle(&self) -> bool {
        self.state.idle
    }

    /// Move the disc. Values are output-pixel top-left, clamped on-screen.
    /// Idle does not block this: a glide already started is allowed to finish,
    /// and the heatmap simply stops choosing a new target. Do not call it
    /// while the layer is parked for the lock, the screensaver, or sleep.
    pub fn set_bubble_pos(&mut self, x: i32, y: i32) {
        let max_x = self.state.output_width.saturating_sub(self.side) as i32;
        let max_y = self.state.output_height.saturating_sub(self.side) as i32;
        self.bubble_x = x.clamp(0, max_x.max(0));
        self.bubble_y = y.clamp(0, max_y.max(0));
        self.unpark_at_bubble();
    }

    pub fn closed(&self) -> bool {
        self.state.closed
    }

    pub fn take_dirty(&mut self) -> bool {
        let d = self.state.dirty;
        self.state.dirty = false;
        d
    }

    fn park_offscreen(&self) {
        if let Some(ls) = &self.state.layer_surface {
            ls.set_margin(-((self.side as i32) * 4), 0, 0, 0);
            if let Some(s) = &self.state.surface {
                s.commit();
            }
        }
    }

    fn unpark_at_bubble(&self) {
        if let Some(ls) = &self.state.layer_surface {
            ls.set_margin(self.bubble_y, 0, 0, self.bubble_x);
            if let Some(s) = &self.state.surface {
                s.commit();
            }
        }
    }

    /// `covered` is the lock screen or the screensaver window. Idle is not a
    /// reason to leave: the figure stays until one of those is actually up,
    /// or the machine is preparing for sleep.
    fn should_hide(&self, covered: bool, sleeping: bool) -> bool {
        covered || sleeping
    }

    /// Full-output copy into the reused memfd (SHM fallback path). Caller
    /// parks the overlay off-screen first so this frame does not include
    /// our pixels.
    fn capture_full_output_shm(&mut self) -> Result<Option<IngressFrame>, String> {
        let qh = self.event_queue.handle();
        let output = self.state.output.clone().ok_or("no wl_output")?;
        let manager = self.state.screencopy.clone().ok_or("no wlr-screencopy")?;
        let shm = self.state.shm.clone().ok_or("no wl_shm")?;

        self.state.capture_spec = None;
        self.state.capture_dmabuf = false;
        self.state.capture_done = false;
        self.state.capture_ready = false;
        self.state.capture_failed = false;
        self.state.capture_y_invert = false;

        let frame = manager.capture_output(0, &output, &qh, ());
        for _ in 0..32 {
            self.event_queue
                .roundtrip(&mut self.state)
                .map_err(|e| format!("screencopy buffer roundtrip: {e}"))?;
            if self.state.capture_failed {
                eprintln!("[overlay] capture failed before buffer_done (shm={:?} dmabuf={})",
                    self.state.capture_spec.is_some(), self.state.capture_dmabuf);
                return Ok(None);
            }
            if self.state.capture_done {
                break;
            }
        }
        let (width, height, stride, format) = match self.state.capture_spec {
            Some(s) => s,
            None => {
                eprintln!(
                    "[overlay] capture: no wl_shm buffer advertised (dmabuf={} done={})",
                    self.state.capture_dmabuf, self.state.capture_done
                );
                return Ok(None);
            }
        };

        let size = stride as usize * height as usize;
        let shm_fd = if self.cap_fd_size >= size {
            self.cap_fd.as_ref().unwrap()
        } else {
            let fd = crate::actors::ingress::screen_wlr::create_anonymous_shm(size)?;
            self.cap_fd = Some(fd);
            self.cap_fd_size = size;
            self.cap_fd.as_ref().unwrap()
        };
        let pool = shm.create_pool(shm_fd.as_fd(), size as i32, &qh, ());
        let buffer = pool.create_buffer(0, width as i32, height as i32, stride as i32, format, &qh, ());
        frame.copy(&buffer);

        for _ in 0..24 {
            self.event_queue
                .roundtrip(&mut self.state)
                .map_err(|e| format!("screencopy ready roundtrip: {e}"))?;
            if self.state.capture_ready || self.state.capture_failed {
                break;
            }
        }
        if !self.state.capture_ready {
            eprintln!(
                "[overlay] capture: copy did not complete (failed={} shm={}x{} stride={})",
                self.state.capture_failed, width, height, stride
            );
            return Ok(None);
        }

        let mmap = crate::actors::ingress::screen_wlr::map_shm_readonly(&shm_fd, size)?;
        let mut rgba = vec![0u8; (width * height * 4) as usize];
        let y_invert = self.state.capture_y_invert;
        for yrow in 0..height as usize {
            let src_y = if y_invert { height as usize - 1 - yrow } else { yrow };
            let row_start = src_y * stride as usize;
            for xcol in 0..width as usize {
                let src = row_start + xcol * 4;
                let dst = (yrow * width as usize + xcol) * 4;
                rgba[dst] = mmap[src + 2];
                rgba[dst + 1] = mmap[src + 1];
                rgba[dst + 2] = mmap[src];
                rgba[dst + 3] = match format {
                    wl_shm::Format::Argb8888 => mmap[src + 3],
                    _ => 255,
                };
            }
        }
        Ok(Some(IngressFrame { width, height, rgba }))
    }

    fn flush_and_dispatch(&mut self) -> Result<(), String> {
        self.event_queue
            .flush()
            .map_err(|e| format!("wayland flush: {e}"))?;
        self.event_queue
            .dispatch_pending(&mut self.state)
            .map_err(|e| format!("wayland dispatch: {e}"))?;
        Ok(())
    }

    fn take_tint_samples(&mut self) -> Vec<TintSample> {
        std::mem::take(&mut self.state.tint_samples)
    }

    fn take_row_input(&mut self) -> Vec<crate::control_row::RowInput> {
        std::mem::take(&mut self.state.row_input)
    }

    fn take_arrow_input(&mut self) -> Vec<crate::document_arrows::ArrowInput> {
        std::mem::take(&mut self.state.arrow_input)
    }

    fn sync_row(&mut self, paint: Option<crate::control_row::Paint>) {
        let qh = self.event_queue.handle();
        row_surface::sync(&mut self.state, &qh, paint.as_ref());
        let waiting = self.state.row.as_ref().is_some_and(|row| !row.configured);
        if waiting {
            if let Err(e) = self.event_queue.roundtrip(&mut self.state) {
                eprintln!("[highlight] row configure: {e}");
            }
        }
        if let Some(paint) = paint.as_ref() {
            if self.state.row.as_ref().is_some_and(|row| row.configured) {
                let qh = self.event_queue.handle();
                row_surface::paint_now(&mut self.state, &qh, paint);
            }
        }
    }

    fn sync_arrows(&mut self, paints: Vec<crate::document_arrows::BubblePaint>) {
        let qh = self.event_queue.handle();
        arrow_surface::sync(&mut self.state, &qh, &paints);
        if arrow_surface::waiting(&self.state) {
            if let Err(e) = self.event_queue.roundtrip(&mut self.state) {
                eprintln!("[highlight] arrow configure: {e}");
            }
        }
        let qh = self.event_queue.handle();
        arrow_surface::paint_now(&mut self.state, &qh, &paints);
    }

    /// One Top-layer surface per visible box. An empty list removes them.
    /// The surface is the measured box plus the paint pad. The returned rects
    /// are the aim marks only, in measured pixels, for the heat mask.
    /// Companion tints stay paint. Width of 0 is none.
    /// `in_rect` ignores a width of 1 or less, so a 1px box is masked as 2.
    fn sync_marks(
        &mut self,
        boxes: &[(String, UvBox)],
        colors: &[(String, MarkColor)],
        aim_ids: &[String],
        held: Option<&str>,
    ) -> [[f32; 4]; 3] {
        let (sw, sh) = (self.state.output_width, self.state.output_height);
        let measured: Vec<(String, i32, i32, i32, i32)> = boxes
            .iter()
            .map(|(id, box_)| {
                let (x, y, w, h) = to_pixels(*box_, sw, sh);
                (id.clone(), x, y, w, h)
            })
            .collect();
        let mut desired: Vec<(String, i32, i32, i32, i32)> = measured
            .iter()
            .map(|(id, x, y, w, h)| {
                let (px, py, pw, ph) = expand_paint_rect(*x, *y, *w, *h, sw, sh);
                (id.clone(), px, py, pw, ph)
            })
            .collect();

        // The open row keeps the surface it opened on, so the X stays on that edge.
        if let Some(id) = held {
            if let Some(mark) = self.state.marks.iter().find(|mark| !mark.dying && mark.id == id) {
                let frozen = (mark.id.clone(), mark.x, mark.y, mark.w, mark.h);
                if let Some(slot) = desired.iter_mut().find(|(want, _, _, _, _)| want == id) {
                    *slot = frozen;
                }
            }
        }

        // Same phrase and a shared pixel: this surface. A new width used to
        // destroy it, and the press died with the generation.
        let mut used = vec![false; desired.len()];
        let mut kill = Vec::new();
        let mut place = Vec::new();
        for (i, mark) in self.state.marks.iter().enumerate() {
            if mark.dying {
                continue;
            }
            let hit = desired.iter().enumerate().find(|(di, (id, x, y, w, h))| {
                !used[*di]
                    && id == &mark.id
                    && rects_share_a_pixel(mark.x, mark.y, mark.w, mark.h, *x, *y, *w, *h)
            });
            match hit {
                Some((di, _)) => {
                    used[di] = true;
                    place.push((i, di));
                }
                None => kill.push(i),
            }
        }
        for (i, di) in place {
            let (_, x, y, w, h) = &desired[di];
            self.place_mark(i, *x, *y, *w, *h);
        }
        for i in kill {
            let generation = self.state.marks[i].generation;
            if self.state.pointer_on.as_ref().is_some_and(|on| on.generation == generation) {
                self.state.pointer_on = None;
            }
            let mark = &mut self.state.marks[i];
            eprintln!("[highlight] {} down", mark.id);
            mark.dying = true;
            if let Some(layer) = mark.layer.take() {
                layer.destroy();
            }
            if let Some(surface) = mark.surface.take() {
                surface.destroy();
            }
        }
        for (di, (id, x, y, w, h)) in desired.iter().enumerate() {
            if used[di] {
                continue;
            }
            if let Err(e) = self.spawn_mark(id, *x, *y, *w, *h) {
                if !self.mark_error_logged {
                    eprintln!("[highlight] {e}");
                    self.mark_error_logged = true;
                }
            }
        }

        let waiting = self
            .state
            .marks
            .iter()
            .any(|m| !m.dying && m.surface.is_some() && !m.configured);
        if waiting {
            if let Err(e) = self.event_queue.roundtrip(&mut self.state) {
                eprintln!("[highlight] configure: {e}");
            }
        }
        for mark in &mut self.state.marks {
            if let Some((_, color)) = colors.iter().find(|(id, _)| id == &mark.id) {
                if mark.color != *color {
                    mark.color = *color;
                    mark.last_paint = None;
                }
            }
        }
        self.paint_marks();
        self.sweep_marks();

        aim_heat_rects(&measured, aim_ids)
    }

    /// Move or resize the surface already up. The generation stays, and so does a press.
    fn place_mark(&mut self, i: usize, x: i32, y: i32, w: i32, h: i32) {
        let (moved, resized, layer, surface) = {
            let mark = &mut self.state.marks[i];
            let moved = x != mark.x || y != mark.y;
            let resized = w != mark.w || h != mark.h;
            if !moved && !resized {
                return;
            }
            mark.x = x;
            mark.y = y;
            mark.w = w;
            mark.h = h;
            if resized {
                mark.configured = false;
                mark.last_paint = None;
            }
            (moved, resized, mark.layer.clone(), mark.surface.clone())
        };
        if resized {
            if let (Some(compositor), Some(surface)) = (self.state.compositor.clone(), surface.clone()) {
                let qh = self.event_queue.handle();
                set_mark_input(&compositor, &qh, &surface, w, h);
            }
        }
        if let Some(layer) = layer.as_ref() {
            if resized {
                layer.set_size(w.max(1) as u32, h.max(1) as u32);
            }
            if moved || resized {
                layer.set_margin(y, 0, 0, x);
            }
        }
        if moved || resized {
            if let Some(surface) = surface.as_ref() {
                surface.commit();
            }
        }
    }

    fn spawn_mark(&mut self, id: &str, x: i32, y: i32, w: i32, h: i32) -> Result<(), String> {
        let compositor = self.state.compositor.clone().ok_or("highlight: no wl_compositor")?;
        let shell = self.state.layer_shell.clone().ok_or("highlight: no layer shell")?;
        let output = self.state.output.clone();
        let qh = self.event_queue.handle();
        self.mark_seq = self.mark_seq.wrapping_add(1);
        let key = format!("{id}:{}", self.mark_seq);
        let surface = compositor.create_surface(&qh, ());
        set_mark_input(&compositor, &qh, &surface, w, h);
        let layer = shell.get_layer_surface(
            &surface,
            output.as_ref(),
            zwlr_layer_shell_v1::Layer::Top,
            format!("pachakutech-mark-{id}"),
            &qh,
            key.clone(),
        );
        layer.set_anchor(zwlr_layer_surface_v1::Anchor::Top | zwlr_layer_surface_v1::Anchor::Left);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(zwlr_layer_surface_v1::KeyboardInteractivity::None);
        layer.set_size(w.max(1) as u32, h.max(1) as u32);
        layer.set_margin(y, 0, 0, x);
        surface.commit();
        self.state.marks.push(Mark {
            id: id.to_string(),
            key,
            generation: u64::from(self.mark_seq),
            color: MarkColor::Yellow,
            x,
            y,
            w,
            h,
            surface: Some(surface),
            layer: Some(layer),
            pool: None,
            buffer: None,
            map: None,
            fd: None,
            stride: 0,
            configured: false,
            configured_w: 0,
            configured_h: 0,
            buf_w: 0,
            buf_h: 0,
            free: true,
            last_paint: None,
            dying: false,
        });
        eprintln!("[highlight] {id} {w}x{h} at {x},{y}");
        Ok(())
    }

    fn paint_marks(&mut self) {
        let phase = self.born.elapsed().as_secs_f32();
        let qh = self.event_queue.handle();
        let Some(shm) = self.state.shm.clone() else {
            return;
        };
        let n = self.state.marks.len();
        for i in 0..n {
            let (bw, bh, key, reuse) = {
                let mark = &self.state.marks[i];
                if mark.dying || !mark.configured {
                    continue;
                }
                let due = mark.last_paint.map(|t| t.elapsed() >= MARK_INTERVAL).unwrap_or(true);
                if !due {
                    continue;
                }
                if mark.buffer.is_some() && !mark.free {
                    continue;
                }
                let bw = if mark.configured_w > 0 { mark.configured_w as i32 } else { mark.w.max(1) };
                let bh = if mark.configured_h > 0 { mark.configured_h as i32 } else { mark.h.max(1) };
                let reuse = mark.buffer.is_some() && mark.buf_w == bw && mark.buf_h == bh;
                (bw, bh, mark.key.clone(), reuse)
            };
            if !reuse {
                release_mark_buffer(&mut self.state.marks[i]);
                if let Err(e) = self.alloc_mark_buffer(i, bw, bh, &shm, &qh, &key) {
                    if !self.mark_error_logged {
                        eprintln!("[highlight] {e}");
                        self.mark_error_logged = true;
                    }
                    continue;
                }
            }
            self.blit_mark(i, bw, bh, phase);
        }
    }

    fn alloc_mark_buffer(
        &mut self,
        i: usize,
        bw: i32,
        bh: i32,
        shm: &wl_shm::WlShm,
        qh: &QueueHandle<OverlayState>,
        key: &str,
    ) -> Result<(), String> {
        let stride = bw.saturating_mul(4);
        let size = stride.saturating_mul(bh);
        if size <= 0 {
            return Err("highlight buffer is empty".into());
        }
        let fd = crate::actors::ingress::screen_wlr::create_anonymous_shm(size as usize)?;
        let pool = shm.create_pool(fd.as_fd(), size, qh, ());
        let buffer = pool.create_buffer(0, bw, bh, stride, wl_shm::Format::Argb8888, qh, key.to_string());
        let map = ShmMap::writable(&fd, size as usize)?;
        let mark = &mut self.state.marks[i];
        mark.pool = Some(pool);
        mark.buffer = Some(buffer);
        mark.map = Some(map);
        mark.fd = Some(fd);
        mark.stride = stride;
        mark.buf_w = bw;
        mark.buf_h = bh;
        mark.free = true;
        Ok(())
    }

    fn blit_mark(&mut self, i: usize, bw: i32, bh: i32, phase: f32) {
        {
            let mark = &mut self.state.marks[i];
            let color = mark.color;
            let Some(map) = mark.map.as_mut() else { return };
            paint_mark(map.bytes(), bw, bh, mark.stride, phase, color);
        }
        {
            let mark = &self.state.marks[i];
            let (Some(buffer), Some(surface)) = (mark.buffer.as_ref(), mark.surface.as_ref()) else {
                return;
            };
            surface.attach(Some(buffer), 0, 0);
            surface.damage_buffer(0, 0, bw, bh);
            surface.commit();
        }
        let mark = &mut self.state.marks[i];
        mark.free = false;
        mark.last_paint = Some(Instant::now());
    }

    fn sweep_marks(&mut self) {
        let mut i = 0;
        while i < self.state.marks.len() {
            if self.state.marks[i].dying && self.state.marks[i].free {
                release_mark_buffer(&mut self.state.marks[i]);
                let mark = &mut self.state.marks[i];
                if let Some(layer) = mark.layer.take() {
                    layer.destroy();
                }
                if let Some(surface) = mark.surface.take() {
                    surface.destroy();
                }
                self.state.marks.remove(i);
            } else {
                i += 1;
            }
        }
    }
}

fn release_mark_buffer(mark: &mut Mark) {
    if let Some(buffer) = mark.buffer.take() {
        buffer.destroy();
    }
    if let Some(pool) = mark.pool.take() {
        pool.destroy();
    }
    mark.map = None;
    mark.fd = None;
    mark.free = true;
}

impl Dispatch<wl_registry::WlRegistry, ()> for OverlayState {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _data: &(),
        _conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global { name, interface, version } = event {
            match interface.as_str() {
                "wl_compositor" if state.compositor.is_none() => {
                    state.compositor = Some(registry.bind(name, version.min(4), qh, ()));
                }
                "wl_output" if state.output.is_none() => {
                    state.output = Some(registry.bind(name, version.min(4), qh, ()));
                }
                "wl_shm" if state.shm.is_none() => {
                    state.shm = Some(registry.bind(name, version.min(1), qh, ()));
                }
                "zwlr_layer_shell_v1" if state.layer_shell.is_none() => {
                    state.layer_shell = Some(registry.bind(name, version.min(4), qh, ()));
                }
                "zwlr_screencopy_manager_v1" if state.screencopy.is_none() => {
                    state.screencopy = Some(registry.bind(name, version.min(3), qh, ()));
                }
                "wl_seat" if state.seat.is_none() => {
                    state.seat = Some(registry.bind(name, version.min(7), qh, ()));
                }
                "ext_idle_notifier_v1" if state.idle_notifier.is_none() => {
                    state.idle_notifier = Some(registry.bind(name, version.min(1), qh, ()));
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, ()> for OverlayState {
    fn event(
        state: &mut Self,
        layer_surface: &zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure { serial, width, height } => {
                layer_surface.ack_configure(serial);
                // Marks use their own user data. Only the disc resizes the swapchain.
                if state.layer_surface.as_ref().is_some_and(|s| s == layer_surface) {
                    if width > 0 {
                        state.width = width;
                    }
                    if height > 0 {
                        state.height = height;
                    }
                    state.configured = true;
                    state.dirty = true;
                }
            }
            zwlr_layer_surface_v1::Event::Closed => {
                if state.layer_surface.as_ref().is_some_and(|s| s == layer_surface) {
                    state.closed = true;
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<zwlr_screencopy_frame_v1::ZwlrScreencopyFrameV1, ()> for OverlayState {
    fn event(
        state: &mut Self,
        _frame: &zwlr_screencopy_frame_v1::ZwlrScreencopyFrameV1,
        event: zwlr_screencopy_frame_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_screencopy_frame_v1::Event::Buffer { format, width, height, stride } => {
                let format = match format {
                    WEnum::Value(f) => f,
                    WEnum::Unknown(_) => wl_shm::Format::Argb8888,
                };
                state.capture_spec = Some((width, height, stride, format));
            }
            zwlr_screencopy_frame_v1::Event::LinuxDmabuf { .. } => state.capture_dmabuf = true,
            zwlr_screencopy_frame_v1::Event::BufferDone => state.capture_done = true,
            zwlr_screencopy_frame_v1::Event::Ready { .. } => state.capture_ready = true,
            zwlr_screencopy_frame_v1::Event::Failed => state.capture_failed = true,
            zwlr_screencopy_frame_v1::Event::Flags { flags } => {
                if let WEnum::Value(f) = flags {
                    state.capture_y_invert =
                        f.contains(zwlr_screencopy_frame_v1::Flags::YInvert);
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_output::WlOutput, ()> for OverlayState {
    fn event(
        state: &mut Self,
        _proxy: &wl_output::WlOutput,
        event: wl_output::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Mode { flags, width, height, .. } = event {
            let current = match flags {
                WEnum::Value(f) => f.contains(wl_output::Mode::Current),
                _ => true,
            };
            if current && width > 0 && height > 0 {
                state.output_width = width as u32;
                state.output_height = height as u32;
            }
        }
    }
}

impl Dispatch<ext_idle_notification_v1::ExtIdleNotificationV1, ()> for OverlayState {
    fn event(
        state: &mut Self,
        _proxy: &ext_idle_notification_v1::ExtIdleNotificationV1,
        event: ext_idle_notification_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            ext_idle_notification_v1::Event::Idled => state.idle = true,
            // Launching the screensaver makes the compositor report seat
            // activity. This event must not clear the screensaver or lock
            // flags — that put the layer back on top of the screensaver.
            ext_idle_notification_v1::Event::Resumed => state.idle = false,
            _ => {}
        }
    }
}

wayland_client::delegate_noop!(OverlayState: ignore wl_compositor::WlCompositor);
wayland_client::delegate_noop!(OverlayState: ignore wl_surface::WlSurface);
wayland_client::delegate_noop!(OverlayState: ignore wl_region::WlRegion);
impl Dispatch<wl_seat::WlSeat, ()> for OverlayState {
    fn event(
        state: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _data: &(),
        _conn: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities { capabilities } = event {
            let caps = match capabilities {
                WEnum::Value(caps) => caps,
                WEnum::Unknown(raw) => wl_seat::Capability::from_bits_truncate(raw),
            };
            if caps.contains(wl_seat::Capability::Pointer) && state.pointer.is_none() {
                state.pointer = Some(seat.get_pointer(qh, ()));
            }
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for OverlayState {
    fn event(
        state: &mut Self,
        _pointer: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter { surface, surface_x, surface_y, .. } => {
                state.pointer_xy = (surface_x, surface_y);
                if let Some(which) = arrow_surface::which(state, &surface) {
                    state.pointer_on = None;
                    state.on_row = false;
                    state.on_arrow = true;
                    state.pointer_origin = arrow_surface::origin(state, which);
                    let x = state.pointer_origin.0 + surface_x as i32;
                    let y = state.pointer_origin.1 + surface_y as i32;
                    state.arrow_input.push(crate::document_arrows::ArrowInput::Pointer { x, y });
                } else if row_surface::is_row(state, &surface) {
                    state.pointer_on = None;
                    state.on_row = true;
                    state.on_arrow = false;
                    if let Some(row) = state.row.as_ref() {
                        state.pointer_origin = (row.origin_x, row.origin_y);
                    }
                    state.row_input.push(crate::control_row::RowInput::Pointer { inside: true });
                } else if let Some(mark) = state.marks.iter().find(|mark| !mark.dying && mark.surface.as_ref() == Some(&surface)) {
                    state.on_row = false;
                    state.pointer_on = Some(PointerOn { id: mark.id.clone(), generation: mark.generation });
                    state.pointer_origin = (mark.x, mark.y);
                    state.row_input.push(crate::control_row::RowInput::Enter {
                        phrase_id: mark.id.clone(),
                        x: mark.x,
                        y: mark.y,
                        w: mark.w,
                        h: mark.h,
                    });
                } else {
                    state.on_row = false;
                    state.on_arrow = false;
                    state.pointer_on = None;
                }
            }
            wl_pointer::Event::Leave { .. } => {
                state.pointer_on = None;
                state.on_row = false;
                if state.on_arrow {
                    state.arrow_input.push(crate::document_arrows::ArrowInput::Leave);
                }
                state.on_arrow = false;
                state.row_input.push(crate::control_row::RowInput::Pointer { inside: false });
            }
            wl_pointer::Event::Motion { surface_x, surface_y, .. } => {
                state.pointer_xy = (surface_x, surface_y);
                if state.on_arrow {
                    let x = state.pointer_origin.0 + surface_x as i32;
                    let y = state.pointer_origin.1 + surface_y as i32;
                    state.arrow_input.push(crate::document_arrows::ArrowInput::Pointer { x, y });
                } else if state.pointer_on.is_some() || state.on_row {
                    state.row_input.push(crate::control_row::RowInput::Motion);
                }
            }
            wl_pointer::Event::Button { button, state: button_state, .. } => {
                let down = matches!(button_state, WEnum::Value(wl_pointer::ButtonState::Pressed));
                let up = matches!(button_state, WEnum::Value(wl_pointer::ButtonState::Released));
                if !down && !up {
                    return;
                }
                let x = state.pointer_origin.0 + state.pointer_xy.0 as i32;
                let y = state.pointer_origin.1 + state.pointer_xy.1 as i32;
                // A press on a document arrow is that bubble. It is not a tint sample.
                if state.on_arrow {
                    if button != crate::task::BTN_LEFT {
                        return;
                    }
                    if down {
                        state.arrow_input.push(crate::document_arrows::ArrowInput::Press { x, y });
                    } else {
                        state.arrow_input.push(crate::document_arrows::ArrowInput::Release { x, y });
                    }
                    return;
                }
                // A press on the row is that square. It is not also a tint sample.
                // The layer origin is the drawn square, including after the field moves it.
                if state.on_row {
                    if button != crate::task::BTN_LEFT {
                        return;
                    }
                    let layer = state.row.as_ref().map(|row| (row.origin_x, row.origin_y)).unwrap_or(state.pointer_origin);
                    let (x, y) = crate::control_row::row_screen_point(
                        state.pointer_origin,
                        layer,
                        state.pointer_xy.0 as i32,
                        state.pointer_xy.1 as i32,
                    );
                    if down {
                        state.row_input.push(crate::control_row::RowInput::Press { x, y });
                    } else {
                        state.row_input.push(crate::control_row::RowInput::Release { x, y });
                    }
                    return;
                }
                if down && state.pointer_on.is_some() {
                    state.row_input.push(crate::control_row::RowInput::Press { x, y });
                } else if up {
                    state.row_input.push(crate::control_row::RowInput::Release { x, y });
                }
                let mark = state.pointer_on.as_ref().map(|on| TintMark { id: on.id.clone(), generation: on.generation });
                state.tint_samples.push(TintSample {
                    down,
                    button,
                    ts_ms: crate::socket::now_ms(),
                    mark,
                });
            }
            wl_pointer::Event::Axis { axis, value, .. } => {
                let vertical = matches!(axis, WEnum::Value(wl_pointer::Axis::VerticalScroll));
                if vertical && value.abs() > f64::EPSILON && (state.pointer_on.is_some() || state.on_row) {
                    state.row_input.push(crate::control_row::RowInput::Scroll);
                }
            }
            _ => {}
        }
    }
}

wayland_client::delegate_noop!(OverlayState: ignore ext_idle_notifier_v1::ExtIdleNotifierV1);
wayland_client::delegate_noop!(OverlayState: ignore wl_shm::WlShm);
wayland_client::delegate_noop!(OverlayState: ignore wl_shm_pool::WlShmPool);
wayland_client::delegate_noop!(OverlayState: ignore wl_buffer::WlBuffer);

impl Dispatch<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, String> for OverlayState {
    fn event(
        state: &mut Self,
        layer_surface: &zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        data: &String,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        let Some(mark) = state.marks.iter_mut().find(|m| m.key == *data) else {
            if let zwlr_layer_surface_v1::Event::Configure { serial, .. } = event {
                layer_surface.ack_configure(serial);
            }
            return;
        };
        match event {
            zwlr_layer_surface_v1::Event::Configure { serial, width, height } => {
                layer_surface.ack_configure(serial);
                mark.configured_w = width;
                mark.configured_h = height;
                mark.configured = true;
            }
            zwlr_layer_surface_v1::Event::Closed => {
                mark.dying = true;
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_buffer::WlBuffer, String> for OverlayState {
    fn event(
        state: &mut Self,
        _proxy: &wl_buffer::WlBuffer,
        event: wl_buffer::Event,
        data: &String,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event {
            if let Some(mark) = state.marks.iter_mut().find(|m| m.key == *data) {
                mark.free = true;
            }
        }
    }
}
wayland_client::delegate_noop!(OverlayState: ignore zwlr_layer_shell_v1::ZwlrLayerShellV1);
wayland_client::delegate_noop!(OverlayState: ignore zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1);

// ===========================================================================
// GPU: swapchain + looking-glass pipeline targeting the layer-shell surface
// ===========================================================================

/// Webcam buffers imported once. `current` is the index the next patch may
/// sample. `retire` holds indexes whose sampling fence has signaled and
/// that can go back to the camera. The camera thread owns the device;
/// this slot never maps a buffer.
struct WebcamSlot {
    images: Vec<DmabufImportedImage>,
    current: Option<usize>,
    retire: Vec<u32>,
    requeue: Option<std::sync::mpsc::Sender<u32>>,
    failed: bool,
    /// The capture thread asked to close the device. Imports stay until the
    /// present fence has signaled, then they are destroyed and the ack is sent.
    drop_pending: bool,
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

    /// Pixel size of the webcam buffer the GPU may sample. None until the
    /// first dequeued frame, so the scheduler does not copy an unfilled buffer.
    pub fn webcam_extent(&self) -> Option<(u32, u32)> {
        let index = self.webcam.current?;
        let image = self.webcam.images.get(index)?;
        (image.width > 0 && image.height > 0).then_some((image.width, image.height))
    }

    fn webcam_view(&self) -> Option<crate::screen_patch::CaptureView> {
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

        let desktop = self.capture_view();
        let webcam = self.webcam_view();
        self.patches.record(
            &vk.device,
            self.command_buffer,
            desktop.as_ref(),
            webcam.as_ref(),
            vk.dmabuf_src_queue_family,
            vk.graphics_queue_family,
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

fn center_margins(output_w: u32, output_h: u32, side: u32) -> (i32, i32) {
    let w = output_w.max(side);
    let h = output_h.max(side);
    (((w - side) / 2) as i32, ((h - side) / 2) as i32)
}

fn disc_origin(output_w: u32, output_h: u32, side: u32) -> (i32, i32) {
    center_margins(output_w, output_h, side)
}

/// Grow to the presence disc or shrink to the observing bubble. The center
/// stays. Drawing waits until the compositor has configured that edge.
fn sync_disc_side(overlay: &mut Overlay, placement: &mut crate::placement::Placement, showing_avatar: bool) {
    let want = if showing_avatar {
        crate::placement::DISC_PX
    } else {
        crate::placement::OBSERVE_PX
    };
    if overlay.side() == want as u32 && placement.disc_px() == want {
        return;
    }
    let (ow, oh) = overlay.output_size();
    let (x, y) = placement.adopt_side(want, ow, oh);
    if overlay.side() != want as u32 {
        overlay.apply_side(want as u32, x, y);
    }
}

fn spawn_hypr_lock_watch(
    locked: Arc<AtomicBool>,
    screensaver: Arc<AtomicBool>,
    force_clear_idle: Arc<AtomicBool>,
) {
    std::thread::Builder::new()
        .name("presence-hypr-lock".into())
        .spawn(move || {
            let Ok(sig) = std::env::var("HYPRLAND_INSTANCE_SIGNATURE") else { return };
            let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
            let path = Path::new(&runtime).join("hypr").join(sig).join(".socket2.sock");
            let Ok(stream) = std::os::unix::net::UnixStream::connect(path) else { return };
            let reader = io::BufReader::new(stream);
            // Hyprland socket2 event formats:
            //   openwindow>>ADDR,WORKSPACE,CLASS,TITLE
            //   closewindow>>ADDR
            // closewindow does NOT include the window class, so we track
            // the screensaver window address from openwindow and match it.
            let mut ss_window_addr: Option<String> = None;
            for line in io::BufRead::lines(reader) {
                let Ok(line) = line else { break };
                if line.starts_with("lock") {
                    locked.store(true, Ordering::Relaxed);
                } else if line.starts_with("unlock") {
                    // Returning from lock is definitive session activity.
                    locked.store(false, Ordering::Relaxed);
                    screensaver.store(false, Ordering::Relaxed);
                    force_clear_idle.store(true, Ordering::Relaxed);
                    ss_window_addr = None;
                } else if line.starts_with("openwindow") && line.contains("org.omarchy.screensaver") {
                    // Extract window address: openwindow>>ADDR,WORKSPACE,CLASS,TITLE
                    if let Some(rest) = line.split(">>").nth(1) {
                        if let Some(addr) = rest.split(',').next() {
                            ss_window_addr = Some(addr.to_string());
                        }
                    }
                    screensaver.store(true, Ordering::Relaxed);
                    eprintln!("[hypr-watch] screensaver open (addr={:?})", ss_window_addr);
                } else if line.starts_with("closewindow") {
                    // closewindow>>ADDR — match by tracked address
                    if let Some(rest) = line.split(">>").nth(1) {
                        let addr = rest.trim();
                        if ss_window_addr.as_deref() == Some(addr) {
                            screensaver.store(false, Ordering::Relaxed);
                            force_clear_idle.store(true, Ordering::Relaxed);
                            ss_window_addr = None;
                            eprintln!("[hypr-watch] screensaver closed (addr={addr})");
                        }
                    }
                }
            }
        })
        .ok();
}

fn spawn_sleep_watch(sleeping: Arc<AtomicBool>) {
    std::thread::Builder::new()
        .name("presence-sleep".into())
        .spawn(move || {
            // stdbuf -oL: dbus-monitor block-buffers when stdout is a pipe,
            // so PrepareForSleep would otherwise sit unread until after
            // the machine had already suspended.
            let child = std::process::Command::new("stdbuf")
                .args([
                    "-oL",
                    "dbus-monitor",
                    "--system",
                    "type='signal',interface='org.freedesktop.login1.Manager',member='PrepareForSleep'",
                ])
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .spawn();
            let Ok(mut child) = child else {
                eprintln!("[overlay] sleep watch failed to start — lid close will not park the layer");
                return;
            };
            let Some(stdout) = child.stdout.take() else { return };
            eprintln!("[overlay] sleep watch on PrepareForSleep");
            let reader = io::BufReader::new(stdout);
            for line in io::BufRead::lines(reader) {
                let Ok(line) = line else { break };
                let l = line.to_ascii_lowercase();
                if l.contains("boolean true") {
                    sleeping.store(true, Ordering::Relaxed);
                    eprintln!("[overlay] preparing for sleep — parking");
                } else if l.contains("boolean false") {
                    sleeping.store(false, Ordering::Relaxed);
                    eprintln!("[overlay] resume from sleep");
                }
            }
            eprintln!("[overlay] sleep watch ended");
        })
        .ok();
}

/// Message type for the capture thread → main loop channel. Either a
/// one-copy dmabuf frame or a CPU-side SHM frame.
enum CaptureMsg {
    Dmabuf(DmabufFrame),
    Shm(IngressFrame),
}

/// Wrapper enum so the capture thread can drop and reconnect either
/// backend (L2 release/recreate) without knowing which one is active.
enum CaptureSource {
    Dmabuf(DmabufScreenSource),
    Shm(WlrScreenSource),
}

impl CaptureSource {
    /// Try dmabuf first (if the device supports it), fall back to SHM.
    fn connect(use_dmabuf: bool) -> Result<Self, String> {
        if use_dmabuf {
            match DmabufScreenSource::connect() {
                Ok(s) => Ok(Self::Dmabuf(s)),
                Err(e) => {
                    eprintln!("[overlay] dmabuf capture client: {e}");
                    eprintln!("[overlay] dmabuf unavailable — falling back to SHM screencopy");
                    match WlrScreenSource::connect() {
                        Ok(s) => Ok(Self::Shm(s)),
                        Err(e2) => Err(format!("dmabuf: {e}; SHM: {e2}")),
                    }
                }
            }
        } else {
            match WlrScreenSource::connect() {
                Ok(s) => Ok(Self::Shm(s)),
                Err(e) => Err(e),
            }
        }
    }

    fn next_frame(&mut self) -> Result<Option<CaptureMsg>, String> {
        match self {
            Self::Dmabuf(s) => s.next_frame().map(|opt| opt.map(CaptureMsg::Dmabuf)),
            Self::Shm(s) => s.next_frame().map(|opt| opt.map(CaptureMsg::Shm)),
        }
    }
}

/// Apply one message from the webcam thread. A yield waits out the present
/// fence before the imported dma-bufs are destroyed, including while the
/// session is hidden and `tick_avatar` is not running.
fn take_webcam_msg(avatar: &mut Option<AvatarActor>, gpu: &mut OverlayGpu, vk: &VulkanContext, msg: WebcamMsg) {
    match msg {
        WebcamMsg::Started { width, height, stride, fds } => {
            if let Err(e) = gpu.adopt_webcam(vk, width, height, stride, fds) {
                eprintln!("[webcam] import failed: {e} — avatar keeps sampling the desktop");
            }
        }
        WebcamMsg::Frame(index) => {
            if !gpu.note_webcam_frame(index) {
                gpu.requeue_webcam(index);
            }
        }
        WebcamMsg::Yielded => {
            let pending = gpu.begin_webcam_yield();
            if let Some(avatar) = avatar.as_mut() {
                for (region, page) in pending {
                    avatar.appearance.revert_incoming(region, page);
                }
            }
            if let Err(e) = gpu.wait_for_present(vk) {
                eprintln!("[webcam] fence wait before releasing the camera: {e}");
            }
            gpu.flush_webcam_retire(vk);
        }
    }
}

/// The last observation the stage published. A hide edge repeats its screen and seat.
struct StageSeen {
    cols: u32,
    rows: u32,
    cell_px: u32,
    screen_w: u32,
    screen_h: u32,
    seat_x: i32,
    seat_y: i32,
    edge: i32,
    talking: bool,
    gesture_theta: f32,
    gesture_yaw: f32,
    presence_id: Option<String>,
    live: bool,
}

impl StageSeen {
    fn empty() -> Self {
        Self {
            cols: 0,
            rows: 0,
            cell_px: 0,
            screen_w: 1,
            screen_h: 1,
            seat_x: 0,
            seat_y: 0,
            edge: 0,
            talking: false,
            gesture_theta: 0.0,
            gesture_yaw: 0.0,
            presence_id: None,
            live: false,
        }
    }
}

/// Store one observation. The stage thread encodes and sends after it releases the slot.
/// A shut gate does not copy `heat`. `Off` leaves both slots empty and binds nothing.
pub fn publish_stage(stage: &crate::stage::StageHub, sample: &crate::stage::StageSample<'_>) {
    if !stage.is_on() {
        return;
    }
    match sample.kind {
        crate::stage::SampleKind::Quiet => {}
        crate::stage::SampleKind::Hide => stage.store_hidden(sample),
        crate::stage::SampleKind::Visible => {
            if !stage.due(crate::monotonic_ns()) {
                return;
            }
            let values = sample.heat.to_vec();
            stage.store_visible(sample, values);
        }
    }
}

fn hide_sample(seen: &StageSeen) -> crate::stage::StageSample<'static> {
    crate::stage::StageSample {
        kind: crate::stage::SampleKind::Hide,
        sampled_ns: crate::monotonic_ns(),
        screen_w: seen.screen_w,
        screen_h: seen.screen_h,
        cols: seen.cols,
        rows: seen.rows,
        cell_px: seen.cell_px,
        heat: &[],
        seat_x: seen.seat_x,
        seat_y: seen.seat_y,
        seat_edge: seen.edge,
        marks: Vec::new(),
        aim: None,
        talking: seen.talking,
        gesture_theta: seen.gesture_theta,
        gesture_yaw: seen.gesture_yaw,
        presence_id: seen.presence_id.clone(),
    }
}

/// Figure center (layer origin plus half the edge) and the output size in pixels.
fn figure_and_screen(overlay: &Overlay) -> ((f32, f32), (f32, f32)) {
    let (x, y) = overlay.bubble_pos();
    let half = overlay.side() as f32 * 0.5;
    let (w, h) = overlay.output_size();
    ((x as f32 + half, y as f32 + half), (w as f32, h as f32))
}

/// One avatar step: pose, deform, project. Fails the process the first time
/// the layer camera leaves the cloud with fewer than 1000 live discs.
fn tick_avatar(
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

/// Last 64 `gpu.draw` durations. Writing one slot does not allocate.
fn note_present(samples: &mut [f32; 64], n: &mut usize, i: &mut usize, logged: &mut Instant, ms: f32) {
    samples[*i] = ms;
    *i = (*i + 1) % samples.len();
    if *n < samples.len() {
        *n += 1;
    }
    if logged.elapsed() < Duration::from_secs(1) || *n == 0 {
        return;
    }
    let filled = if *n < samples.len() { &samples[..*n] } else { &samples[..] };
    eprintln!("{}", crate::screen_heat::present_line(filled));
    *logged = Instant::now();
}

/// Combined Wayland + Unix-socket loop. One thread: pipeline is `!Send`.
///
/// Spawns a capture thread that uses `wlr-screencopy` with dmabuf (preferred)
/// or SHM (fallback). The capture thread is **gated by session activity**:
/// when the session is locked, under the screensaver, or preparing for
/// sleep, the capture thread pauses (L1), releases its screencopy client
/// (L2), and waits on a condvar. The GPU feed retains the last good frame
/// (L3) so return-to-session can present immediately.
///
/// The GPU feed always starts on SHM and switches to dmabuf when the first
/// dmabuf frame arrives — so a failed dmabuf path never causes a black
/// screen.
pub fn run(
    overlay: &mut Overlay,
    gpu: &mut OverlayGpu,
    vk: &VulkanContext,
    pipeline: &SplatPipeline,
    socket_path: &Path,
    command_socket: &Path,
    sidecar_socket: &Path,
    avatar: &mut Option<AvatarActor>,
    mut expand: Option<&mut AvatarExpand>,
) -> Result<(), String> {
    let text_memory = std::sync::Arc::new(crate::screen_text::TextMemory::new(std::sync::Arc::new(
        crate::screen_text::GlassStamp::new(),
    )));
    let speech_board = avatar.as_ref().map(|a| a.speech.board()).unwrap_or_else(crate::speech::SpeechBoard::new);
    let mut server = SocketServer::bind(socket_path, command_socket, sidecar_socket, text_memory.clone(), speech_board)
        .map_err(|e| format!("socket bind: {e}"))?;
    if let Ok(watch) = std::env::var("PRESENCE_LEDGER_WATCH") {
        if !watch.is_empty() {
            server.attach_ledger_watch(&watch);
        }
    }
    server.attach_projects_from_env();
    let map_ends = server.take_map_ends();
    server.queue_pending_sources();
    let _pid = crate::socket::PidFile::create(socket_path).map_err(|e| format!("pid file: {e}"))?;
    server.set_avatar_available(avatar.is_some());
    let stage_hub = crate::stage::open_from_env();
    let mut stage_seen = StageSeen::empty();

    let locked = Arc::new(AtomicBool::new(false));
    let screensaver = Arc::new(AtomicBool::new(false));
    let sleeping = Arc::new(AtomicBool::new(false));
    // Set by the lock/screensaver watch threads when they detect definitive
    // session activity (unlock, screensaver dismiss). The main loop consumes
    // this to force-clear the `idle` flag, which can otherwise get stuck
    // after a lock/screensaver cycle.
    let force_clear_idle = Arc::new(AtomicBool::new(false));
    // L1/L2: the capture thread checks this before each frame. When false,
    // it drops its client (L2) and waits on `capture_wake`.
    let capture_enabled = Arc::new(AtomicBool::new(true));
    let capture_wake: Arc<(std::sync::Mutex<()>, std::sync::Condvar)> =
        Arc::new((std::sync::Mutex::new(()), std::sync::Condvar::new()));

    spawn_hypr_lock_watch(locked.clone(), screensaver.clone(), force_clear_idle.clone());
    spawn_sleep_watch(sleeping.clone());

    let mut last_capture = Instant::now() - CAPTURE_INTERVAL;
    let (bx0, by0) = overlay.bubble_pos();
    let mut placement = crate::placement::Placement::sized(bx0, by0, crate::placement::OBSERVE_PX);
    let mut place_clock = Instant::now();
    let mut last_avatar;
    let mut avatar_frame: u32 = 1;
    let mut projection_checked = false;
    let mut parked = false;
    let mut was_hide = false; // tracks hide → !hide transitions for force-present
    let (frame_tx, frame_rx) = std::sync::mpsc::sync_channel::<CaptureMsg>(1);

    let use_dmabuf = vk.supports_zero_copy_capture();
    crate::screen_text::spawn(text_memory.clone(), capture_enabled.clone(), gpu.heat_field_slot());
    if let Some(ends) = map_ends {
        crate::map_worker::spawn(ends);
    }

    // --- Unified capture thread (dmabuf preferred, SHM fallback) ---
    // L1: pauses when `capture_enabled` is false (session inactive).
    // L2: drops the screencopy client on pause, reconnects on resume.
    // L3: the GPU feed retains the last good frame across the pause.
    {
        let cap_enabled = capture_enabled.clone();
        let cap_wake = capture_wake.clone();
        let _ = frame_tx; // moved into the closure
        std::thread::Builder::new()
            .name("presence-capture".into())
            .spawn(move || {
                let mut src: Option<CaptureSource> = None;
                let mut consecutive_failures = 0u32;
                loop {
                    // L1: check capture_enabled before each frame.
                    if !cap_enabled.load(Ordering::Relaxed) {
                        // L2: drop the client.
                        if src.is_some() {
                            src = None;
                            eprintln!("[overlay] capture paused — screencopy client released");
                        }
                        // Wait until capture is re-enabled.
                        while !cap_enabled.load(Ordering::Relaxed) {
                            let (lock, cvar) = &*cap_wake;
                            let guard = lock.lock().unwrap();
                            let _ = cvar.wait_timeout(guard, Duration::from_secs(1));
                        }
                        eprintln!("[overlay] capture resumed — reconnecting screencopy client");
                        consecutive_failures = 0;
                    }

                    // L2: (re)connect if we don't have a client.
                    if src.is_none() {
                        match CaptureSource::connect(use_dmabuf) {
                            Ok(s) => src = Some(s),
                            Err(e) => {
                                eprintln!("[overlay] capture connect failed: {e}");
                                std::thread::sleep(CAPTURE_INTERVAL * 5);
                                continue;
                            }
                        }
                    }

                    // Capture one frame.
                    let result = src.as_mut().unwrap().next_frame();
                    match result {
                        Ok(Some(msg)) => {
                            consecutive_failures = 0;
                            // try_send: if the main loop is hidden (not
                            // consuming), drop the frame rather than block
                            // — capture_enabled will be checked next loop.
                            let _ = frame_tx.try_send(msg);
                        }
                        Ok(None) => {
                            consecutive_failures = consecutive_failures.saturating_add(1);
                        }
                        Err(e) => {
                            consecutive_failures = consecutive_failures.saturating_add(1);
                            eprintln!("[overlay] capture error: {e}");
                        }
                    }

                    // Sleep between captures — using the condvar so a
                    // capture_enabled change can wake us immediately.
                    let delay = if consecutive_failures > 3 {
                        CAPTURE_INTERVAL * 3
                    } else {
                        CAPTURE_INTERVAL
                    };
                    let (lock, cvar) = &*cap_wake;
                    let guard = lock.lock().unwrap();
                    let _ = cvar.wait_timeout(guard, delay);
                }
            })
            .map_err(|e| format!("capture thread: {e}"))?;
        println!("[overlay] capture thread started ({} mode, gated by session activity)",
            if use_dmabuf { "dmabuf" } else { "SHM" });
    }

    let (requeue_tx, requeue_rx) = std::sync::mpsc::channel();
    gpu.set_webcam_requeue(requeue_tx);
    let webcam_rx = webcam_dmabuf::spawn(
        webcam_dmabuf::device_path(),
        capture_enabled.clone(),
        capture_wake.clone(),
        requeue_rx,
    );

    let (projected, projected_bytes) = pipeline.projected_buffer();
    gpu.attach_splats(vk, projected, projected_bytes)?;
    sync_disc_side(
        overlay,
        &mut placement,
        avatar.as_ref().is_some_and(|a| a.visible),
    );
    let (figure, screen) = figure_and_screen(overlay);
    tick_avatar(
        avatar,
        pipeline,
        expand.as_deref_mut(),
        gpu,
        vk,
        &mut server,
        &stage_hub,
        1.0 / 30.0,
        &mut avatar_frame,
        &mut projection_checked,
        figure,
        screen,
    )?;
    last_avatar = Instant::now();
    let mut present_ms = [0f32; 64];
    let mut present_n = 0usize;
    let mut present_i = 0usize;
    let mut present_at = Instant::now();
    let extent = overlay.extent();
    if extent.width == overlay.side() && extent.height == overlay.side() {
        let (bx, by) = overlay.bubble_pos();
        let (ow, oh) = overlay.output_size();
        gpu.set_lens_place(bx, by, ow, oh);
        let engine_frame = text_memory.glass().frame.load(Ordering::Relaxed);
        let present_started = Instant::now();
        gpu.draw(vk, engine_frame)?;
        note_present(
            &mut present_ms,
            &mut present_n,
            &mut present_i,
            &mut present_at,
            present_started.elapsed().as_secs_f32() * 1000.0,
        );
    }

    let wl_fd = overlay.event_queue.as_fd().as_raw_fd();
    loop {
        if overlay.closed() {
            println!("[overlay] compositor closed the layer surface");
            break;
        }
        overlay.flush_and_dispatch()?;
        let samples = overlay.take_tint_samples();
        server.apply_tint_samples(samples);
        let (screen_w, screen_h) = overlay.output_size();
        server.apply_row_input(overlay.take_row_input(), screen_w as i32, screen_h as i32);
        server.apply_arrow_input(overlay.take_arrow_input(), screen_w as i32, screen_h as i32);
        if overlay.take_dirty() {
            let extent = overlay.extent();
            if extent.width != gpu.extent.width || extent.height != gpu.extent.height {
                gpu.recreate(vk, extent)?;
            }
        }

        server.tick_tasks();
        if server.pump(pipeline).map_err(|e| format!("socket pump: {e}"))? {
            println!("[socket] shutdown requested");
            capture_enabled.store(false, Ordering::Relaxed);
            {
                let (lock, cvar) = &*capture_wake;
                let _guard = lock.lock().unwrap();
                cvar.notify_all();
            }
            break;
        }

        // Consume force_clear_idle from the lock/screensaver watch threads.
        if force_clear_idle.swap(false, Ordering::Relaxed) {
            overlay.state.idle = false;
        }

        let hide = overlay.should_hide(
            locked.load(Ordering::Relaxed) || screensaver.load(Ordering::Relaxed),
            sleeping.load(Ordering::Relaxed),
        );
        let held = server.row_held_phrase();
        let mark_rects = if hide {
            overlay.sync_marks(&[], &[], &[], None)
        } else {
            let boxes = server.visible_interests();
            let colors = server.mark_colors();
            let aims = server.visible_aim_ids();
            overlay.sync_marks(&boxes, &colors, &aims, held.as_deref())
        };
        if hide {
            overlay.sync_row(None);
            overlay.sync_arrows(Vec::new());
        } else {
            let (screen_w, screen_h) = overlay.output_size();
            overlay.sync_row(server.row_paint(screen_w as i32, screen_h as i32));
            overlay.sync_arrows(server.arrow_paint(screen_w as i32, screen_h as i32));
        }
        gpu.set_heat_marks(mark_rects);

        // --- Session ingress power policy (L1 + L2 + L3) ---
        // Edge-triggered: only act on hide transitions, not steady-state.
        if hide != was_hide {
            eprintln!("[overlay] hide transition {} -> {} (idle={}, locked={}, ss={}, sleep={})",
                was_hide, hide,
                overlay.state.idle,
                locked.load(Ordering::Relaxed),
                screensaver.load(Ordering::Relaxed),
                sleeping.load(Ordering::Relaxed));
            if hide {
                // ENTER_INACTIVE: stop capture, release producers.
                capture_enabled.store(false, Ordering::Relaxed);
                {
                    let (lock, cvar) = &*capture_wake;
                    let _guard = lock.lock().unwrap();
                    cvar.notify_all();
                }
                println!("[overlay] session inactive — ingress producers paused");
            } else {
                // ENTER_ACTIVE: restart capture, force-present cached frame (L3).
                capture_enabled.store(true, Ordering::Relaxed);
                {
                    let (lock, cvar) = &*capture_wake;
                    let _guard = lock.lock().unwrap();
                    cvar.notify_all();
                }
                println!("[overlay] session active — ingress producers resuming");
            }
        }
        was_hide = hide;

        if hide {
            if stage_seen.live {
                let sample = hide_sample(&stage_seen);
                publish_stage(&stage_hub, &sample);
                stage_seen.live = false;
            }
            text_memory.glass().disc_side.store(0, Ordering::Relaxed);
            // The capture thread blocks on the yield ack. Drain it here too:
            // this branch does not tick, and a Yielded left in the channel
            // would keep the camera open for the whole time we are hidden.
            while let Ok(msg) = webcam_rx.try_recv() {
                take_webcam_msg(avatar, gpu, vk, msg);
            }
            if !parked {
                overlay.park_offscreen();
                parked = true;
                println!(
                    "[overlay] hidden (lock={}, screensaver={}, sleep={})",
                    locked.load(Ordering::Relaxed),
                    screensaver.load(Ordering::Relaxed),
                    sleeping.load(Ordering::Relaxed),
                );
            }
        } else {
            sync_disc_side(
                overlay,
                &mut placement,
                avatar.as_ref().is_some_and(|a| a.visible),
            );
            if parked {
                overlay.unpark_at_bubble();
                parked = false;
                let (bx, by) = overlay.bubble_pos();
                placement.reset(bx, by);
                place_clock = Instant::now();
                // Force a tick and a present this iteration, without waiting
                // on a fresh capture. The disc should show the avatar now.
                last_avatar = Instant::now() - AVATAR_TICK;
                last_capture = Instant::now() - CAPTURE_INTERVAL;
            }
            let mut got = false;
            while let Ok(msg) = frame_rx.try_recv() {
                static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                if !ONCE.swap(true, Ordering::Relaxed) {
                    match &msg {
                        CaptureMsg::Dmabuf(f) => println!(
                            "[overlay] dmabuf capture ok {}x{} format=0x{:08X}",
                            f.width, f.height, f.drm_format
                        ),
                        CaptureMsg::Shm(f) => println!(
                            "[overlay] capture ok {}x{} ({} bytes)",
                            f.width, f.height, f.rgba.len()
                        ),
                    }
                }
                match msg {
                    CaptureMsg::Dmabuf(frame) => {
                        if !gpu.is_dmabuf() {
                            if let Err(e) = gpu.switch_to_dmabuf(vk) {
                                eprintln!("[overlay] switch_to_dmabuf failed: {e} — staying on SHM");
                                continue;
                            }
                        }
                        gpu.import_screen(vk, &frame);
                    }
                    CaptureMsg::Shm(frame) => {
                        gpu.upload_screen(&frame);
                    }
                }
                got = true;
            }
            while let Ok(msg) = webcam_rx.try_recv() {
                take_webcam_msg(avatar, gpu, vk, msg);
            }
            let avatar_due = last_avatar.elapsed() >= AVATAR_TICK;
            if avatar_due {
                let dt = last_avatar.elapsed().as_secs_f32().clamp(1.0 / 120.0, 0.1);
                let (figure, screen) = figure_and_screen(overlay);
                tick_avatar(
                    avatar,
                    pipeline,
                    expand.as_deref_mut(),
                    gpu,
                    vk,
                    &mut server,
                    &stage_hub,
                    dt,
                    &mut avatar_frame,
                    &mut projection_checked,
                    figure,
                    screen,
                )?;
                last_avatar = Instant::now();
            }
            // A bind or unbind lands inside the tick above. Size follows that,
            // and the draw below waits until the compositor configures it.
            sync_disc_side(
                overlay,
                &mut placement,
                avatar.as_ref().is_some_and(|a| a.visible),
            );
            let extent = overlay.extent();
            let sized = extent.width == overlay.side() && extent.height == overlay.side();
            if sized && (got || avatar_due || last_capture.elapsed() >= CAPTURE_INTERVAL) {
                let (bx, by) = overlay.bubble_pos();
                let (ow, oh) = overlay.output_size();
                gpu.set_heat_disc(bx, by, overlay.side() as i32);
                text_memory.glass().disc_x.store(bx, Ordering::Relaxed);
                text_memory.glass().disc_y.store(by, Ordering::Relaxed);
                text_memory.glass().disc_side.store(overlay.side() as i32, Ordering::Relaxed);
                gpu.set_lens_place(bx, by, ow, oh);
                let engine_frame = text_memory.glass().frame.load(Ordering::Relaxed);
                let present_started = Instant::now();
                gpu.draw(vk, engine_frame)?;
                note_present(
                    &mut present_ms,
                    &mut present_n,
                    &mut present_i,
                    &mut present_at,
                    present_started.elapsed().as_secs_f32() * 1000.0,
                );
                if got || last_capture.elapsed() >= CAPTURE_INTERVAL {
                    // The counter is about to move. A draw that left no grid
                    // must not keep a field stamped for the frame before this one.
                    gpu.note_heat_frame_advanced();
                    last_capture = Instant::now();
                    text_memory.glass().frame.fetch_add(1, Ordering::Relaxed);
                }
            }
            let dt = place_clock.elapsed().as_secs_f32();
            place_clock = Instant::now();
            let (ow, oh) = overlay.output_size();
            let grid = gpu.take_heat_grid();
            let sampled_ns = crate::monotonic_ns();
            let (x, y) = placement.tick(grid.as_ref(), dt, overlay.is_idle(), ow, oh);
            if (x, y) != overlay.bubble_pos() {
                overlay.set_bubble_pos(x, y);
            }
            if let Some(grid) = grid.as_ref() {
                let presence = avatar.as_ref().and_then(|a| a.bound_presence.clone());
                let aim = presence.as_deref().and_then(|id| {
                    server.visible_aim_target(id).map(|(mark_id, box_)| crate::stage::StageAim {
                        id: mark_id,
                        u: box_.u,
                        v: box_.v,
                        w: box_.w,
                        h: box_.h,
                    })
                });
                let talking = avatar.as_ref().is_some_and(|a| a.speech.stage_talking());
                let (gesture_theta, gesture_yaw) = avatar.as_ref().map(|a| a.stage_gesture()).unwrap_or((0.0, 0.0));
                let edge = overlay.side() as i32;
                let aim_ids = server.visible_aim_ids();
                let interests = server.visible_interests();
                let marks = crate::stage::marks_for_aims(&aim_ids, &interests, ow, oh);
                publish_stage(
                    &stage_hub,
                    &crate::stage::StageSample {
                        kind: crate::stage::SampleKind::Visible,
                        sampled_ns,
                        screen_w: ow,
                        screen_h: oh,
                        cols: grid.cols,
                        rows: grid.rows,
                        cell_px: grid.cell_px,
                        heat: &grid.heat,
                        seat_x: x,
                        seat_y: y,
                        seat_edge: edge,
                        marks,
                        aim,
                        talking,
                        gesture_theta,
                        gesture_yaw,
                        presence_id: presence.clone(),
                    },
                );
                stage_seen = StageSeen {
                    cols: grid.cols,
                    rows: grid.rows,
                    cell_px: grid.cell_px,
                    screen_w: ow,
                    screen_h: oh,
                    seat_x: x,
                    seat_y: y,
                    edge,
                    talking,
                    gesture_theta,
                    gesture_yaw,
                    presence_id: presence,
                    live: true,
                };
            }
        }

        let mut fds = vec![libc::pollfd { fd: wl_fd, events: libc::POLLIN, revents: 0 }];
        for fd in server.listener_fds() {
            fds.push(libc::pollfd { fd, events: libc::POLLIN, revents: 0 });
        }
        for fd in server.client_fds() {
            fds.push(libc::pollfd { fd, events: libc::POLLIN, revents: 0 });
        }

        overlay.event_queue.flush().map_err(|e| format!("wayland flush: {e}"))?;
        let read_guard = overlay.event_queue.prepare_read();
        let poll_ms = if hide { 100 } else { 16 };
        let n = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, poll_ms) };
        if n < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                drop(read_guard);
                continue;
            }
            drop(read_guard);
            return Err(format!("poll: {err}"));
        }
        if fds[0].revents & libc::POLLIN != 0 {
            if let Some(guard) = read_guard {
                guard.read().map_err(|e| format!("wayland read: {e}"))?;
            }
        } else {
            drop(read_guard);
        }
    }
    Ok(())
}
