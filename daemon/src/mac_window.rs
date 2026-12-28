//! Disc window. A non-activating panel, click-through except on a mark.
//! MoltenVK presents the same swapchain the Linux layer uses. ScreenCaptureKit
//! fills the shared-memory frame. AVFoundation fills the webcam slot.
//! The system voice is AVSpeechSynthesizer.

use crate::avatar::AvatarActor;
use crate::avatar_expand::AvatarExpand;
use crate::control_row::RowInput;
use crate::highlight::{aim_heat_rects, expand_paint_rect, rects_share_a_pixel, to_pixels, MarkColor, UvBox};
use crate::mac_geom::{cocoa_frame, top_left_px};
use crate::overlay_gpu::{tick_avatar, OverlayGpu};
use crate::pipeline::SplatPipeline;
use crate::socket::SocketServer;
use crate::task::{TintMark, TintSample, BTN_LEFT};
use crate::vulkan::VulkanContext;
use ash::vk;
use std::collections::HashMap;
use std::ffi::{c_void, CString};
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

use super::{
    avatar_autoload, avatar_manifest, command_socket_path, sidecar_socket_path, socket_path,
    ARTIFACT_SLOTS, AVATAR_SLOTS, PIPELINE_CAPACITY,
};

const AVATAR_TICK: Duration = Duration::from_millis(33);
const PRESENT_INTERVAL: Duration = Duration::from_millis(100);
/// Above normal windows. Marks sit one level under the disc.
const MARK_LEVEL: isize = 3;
const DISC_LEVEL: isize = 4;
/// `NSWindowStyleMaskNonactivatingPanel`.
const NONACTIVATING: usize = 1 << 7;
/// `NSBackingStoreBuffered`.
const BUFFERED: usize = 2;
/// Join all spaces, stationary, ignore the cycle, auxiliary in fullscreen.
const COLLECTION: usize = 1 | (1 << 4) | (1 << 6) | (1 << 8);
/// Entered/exited, always, and the visible bounds.
const TRACKING: usize = 0x01 | 0x80 | 0x200;

#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
struct NsPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
struct NsSize {
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
struct NsRect {
    origin: NsPoint,
    size: NsSize,
}

enum Stop {
    /// The panel could not be created. The caller prints `mac: no display`.
    NoDisplay,
    /// Missing loader or a surface that never comes up. One line, no draw.
    Vulkan(String),
    /// Any later failure. The string is the whole log line.
    Line(String),
}

enum MacIn {
    Tint(TintSample),
    Row(RowInput),
}

#[derive(Clone)]
struct Hit {
    id: String,
    generation: u64,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

struct MarkWin {
    id: String,
    generation: u64,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    color: MarkColor,
    panel: *mut c_void,
}

static IN: Mutex<Vec<MacIn>> = Mutex::new(Vec::new());
static HITS: Mutex<HashMap<usize, Hit>> = Mutex::new(HashMap::new());
static NEXT_GEN: AtomicU64 = AtomicU64::new(1);

/// The macos process draws here. A missing Vulkan loader logs one line and
/// exits. A missing screen logs `mac: no display` and returns.
pub fn open() {
    match run() {
        Ok(()) => {}
        Err(Stop::NoDisplay) => eprintln!("mac: no display"),
        Err(Stop::Vulkan(e)) => {
            eprintln!("[vulkan] failed to initialize: {e}");
            std::process::exit(1);
        }
        Err(Stop::Line(e)) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

fn run() -> Result<(), Stop> {
    if let Err(e) = VulkanContext::probe_loader() {
        return Err(Stop::Vulkan(e));
    }
    println!("pachakutech-presence-daemon starting...");

    let pool = Pool::new();
    let app = cls("NSApplication");
    if app.is_null() {
        return Err(Stop::NoDisplay);
    }
    let app = send0(app, sel("sharedApplication"));
    send1::<(), isize>(app, sel("setActivationPolicy:"), 1);
    send0::<()>(app, sel("finishLaunching"));

    let screen = send0::<*mut c_void>(cls("NSScreen"), sel("mainScreen"));
    if screen.is_null() {
        return Err(Stop::NoDisplay);
    }
    let geom = screen_geom(screen);
    let side = crate::placement::OBSERVE_PX;
    let left = ((geom.px_w as i32) - side) / 2;
    let top = ((geom.px_h as i32) - side) / 2;
    let frame = ns_frame(&geom, left, top, side);
    let panel = make_panel(frame, DISC_LEVEL, true);
    if panel.is_null() {
        return Err(Stop::NoDisplay);
    }
    let disc = Disc { panel };
    let layer = install_metal(&disc, &geom, side);
    if layer.is_null() {
        return Err(Stop::NoDisplay);
    }

    let vk = VulkanContext::init_for_metal(layer).map_err(Stop::Vulkan)?;
    println!(
        "[vulkan] device: {} | zero-copy dma_buf import: {}",
        vk.device_name,
        if vk.supports_dma_buf_import {
            "yes"
        } else {
            "no (falls back to a copy path once one exists)"
        }
    );

    let extent = vk::Extent2D { width: side as u32, height: side as u32 };
    let capture = vk::Extent2D {
        width: geom.px_w.max(1),
        height: geom.px_h.max(1),
    };
    let mut gpu = OverlayGpu::new(&vk, extent, capture).map_err(|e| Stop::Line(format!("[overlay] gpu: {e}")))?;

    let pipeline = SplatPipeline::new(&vk, PIPELINE_CAPACITY, ARTIFACT_SLOTS)
        .map_err(|e| Stop::Line(format!("[pipeline] failed to create: {e}")))?;
    match pipeline.smoke() {
        Ok(summary) => println!("[pipeline] {summary}"),
        Err(e) => return Err(Stop::Line(format!("[pipeline] smoke tick failed: {e}"))),
    }

    let autoload = avatar_autoload();
    let manifest = avatar_manifest();
    let mut avatar = load_avatar(&manifest, autoload, &mut gpu, &vk)?;
    let mut expand = load_expand(&vk, &pipeline, avatar.as_mut());

    let path = socket_path();
    let command = command_socket_path();
    let sidecar = sidecar_socket_path();
    let text_memory = std::sync::Arc::new(crate::screen_text::TextMemory::new(std::sync::Arc::new(
        crate::screen_text::GlassStamp::new(),
    )));
    let speech_board = avatar
        .as_ref()
        .map(|a| a.speech.board())
        .unwrap_or_else(crate::speech::SpeechBoard::new);
    let mut server = SocketServer::bind(&path, &command, &sidecar, text_memory.clone(), speech_board)
        .map_err(|e| Stop::Line(format!("[socket] bind: {e}")))?;
    if let Ok(watch) = std::env::var("PRESENCE_LEDGER_WATCH") {
        if !watch.is_empty() {
            server.attach_ledger_watch(&watch);
        }
    }
    server.attach_projects_from_env();
    let map_ends = server.take_map_ends();
    server.queue_pending_sources();
    let _pid = crate::socket::PidFile::create(&path).map_err(|e| Stop::Line(format!("[socket] pid file: {e}")))?;
    server.set_avatar_available(avatar.is_some());
    let _stage = crate::stage::open_from_env();
    if let Some(ends) = map_ends {
        crate::map_worker::spawn(ends);
    }

    let (projected, projected_bytes) = pipeline.projected_buffer();
    gpu.attach_splats(&vk, projected, projected_bytes)
        .map_err(|e| Stop::Line(format!("[overlay] splats: {e}")))?;

    let frames = crate::actors::ingress::frame_slot::FrameSlot::new();
    let mut frame_cursor = crate::actors::ingress::frame_slot::SlotCursor::new();
    let (capturing, _capture) = crate::mac_capture::open(screen, geom.px_w, geom.px_h, frames.clone());
    if capturing {
        crate::screen_text::spawn_from_slot(text_memory.clone(), frames.clone(), gpu.heat_field_slot());
    }

    let cameras = crate::actors::ingress::camera_frame::CameraSlot::new();
    let mut camera_seen = 0u64;
    let mut camera_fault = false;
    let (_camera_ok, _camera) = crate::mac_camera::open(cameras.clone());

    send0::<()>(disc.panel, sel("orderFrontRegardless"));

    let mut placement = crate::placement::Placement::sized(left, top, side);
    let mut place_clock = Instant::now();
    let mut last_avatar = Instant::now() - AVATAR_TICK;
    let mut last_present = Instant::now() - PRESENT_INTERVAL;
    let mut avatar_frame: u32 = 1;
    let mut projection_checked = false;
    let mut marks: Vec<MarkWin> = Vec::new();
    let mut mark_error_logged = false;
    let mut seat = (left, top);
    let mut placed_rect = frame;
    let mut present_ms = [0f32; 64];
    let mut present_n = 0usize;
    let mut present_i = 0usize;
    let mut present_at = Instant::now();

    loop {
        let frame_pool = Pool::new();
        pump_events(app);
        let geom = screen_geom(screen);
        let (sw, sh) = (geom.px_w, geom.px_h);
        let batch = std::mem::take(&mut *IN.lock().expect("mark input"));
        let mut tints = Vec::new();
        let mut rows = Vec::new();
        for item in batch {
            match item {
                MacIn::Tint(sample) => tints.push(sample),
                MacIn::Row(row) => rows.push(row),
            }
        }
        server.apply_tint_samples(tints);
        server.apply_row_input(rows, sw as i32, sh as i32);
        server.tick_tasks();
        if server.pump(&pipeline).map_err(|e| Stop::Line(format!("[socket] pump: {e}")))? {
            println!("[socket] shutdown requested");
            break;
        }

        let held = server.row_held_phrase();
        let boxes = server.visible_interests();
        let colors = server.mark_colors();
        let aims = server.visible_aim_ids();
        let heat = sync_marks(
            &mut marks,
            &geom,
            sw,
            sh,
            &boxes,
            &colors,
            &aims,
            held.as_deref(),
            &mut mark_error_logged,
        );
        gpu.set_heat_marks(heat);

        let avatar_due = last_avatar.elapsed() >= AVATAR_TICK;
        if avatar_due {
            let dt = last_avatar.elapsed().as_secs_f32().clamp(1.0 / 120.0, 0.1);
            let (bx, by) = seat;
            let half = placement.disc_px() as f32 * 0.5;
            tick_avatar(
                &mut avatar,
                &pipeline,
                expand.as_mut(),
                &mut gpu,
                &vk,
                &mut server,
                &_stage,
                dt,
                &mut avatar_frame,
                &mut projection_checked,
                (bx as f32 + half, by as f32 + half),
                (sw as f32, sh as f32),
            )
            .map_err(Stop::Line)?;
            last_avatar = Instant::now();
        }

        let showing = avatar.as_ref().is_some_and(|a| a.visible);
        let want = if showing { crate::placement::DISC_PX } else { crate::placement::OBSERVE_PX };
        if placement.disc_px() != want {
            seat = placement.adopt_side(want, sw, sh);
        }
        if gpu.layer_extent().width != want as u32 || gpu.layer_extent().height != want as u32 {
            let _ = send1::<(), NsSize>(
                layer,
                sel("setDrawableSize:"),
                NsSize { width: want as f64, height: want as f64 },
            );
            gpu.recreate(&vk, vk::Extent2D { width: want as u32, height: want as u32 })
                .map_err(|e| Stop::Line(format!("[overlay] gpu: {e}")))?;
        }

        let mut got = false;
        if let Some(frame) = frames.poll(&mut frame_cursor) {
            gpu.upload_screen(&frame);
            got = true;
        }
        let mut cam = false;
        if let Some(frame) = cameras.poll(&mut camera_seen) {
            match gpu.upload_camera(&vk, &frame) {
                Ok(first) => {
                    cam = true;
                    if first {
                        println!(
                            "{}",
                            crate::actors::ingress::camera_frame::camera_started_line(
                                frame.width,
                                frame.height,
                                frame.yuyv.len(),
                            )
                        );
                    }
                }
                Err(e) => {
                    if !camera_fault {
                        camera_fault = true;
                        eprintln!("[webcam] {e}");
                    }
                }
            }
        }
        let present_due = last_present.elapsed() >= PRESENT_INTERVAL;
        let sized = gpu.layer_extent().width == want as u32 && gpu.layer_extent().height == want as u32;
        if sized && (got || cam || avatar_due || present_due) {
            let (bx, by) = seat;
            let rect = ns_frame(&geom, bx, by, want);
            if rect != placed_rect {
                send2::<(), NsRect, u8>(disc.panel, sel("setFrame:display:"), rect, 1);
                placed_rect = rect;
            }
            gpu.set_heat_disc(bx, by, want);
            text_memory.glass().disc_x.store(bx, Ordering::Relaxed);
            text_memory.glass().disc_y.store(by, Ordering::Relaxed);
            text_memory.glass().disc_side.store(want, Ordering::Relaxed);
            gpu.set_lens_place(bx, by, sw, sh);
            let engine_frame = text_memory.glass().frame.load(Ordering::Relaxed);
            let started = Instant::now();
            gpu.draw(&vk, engine_frame).map_err(|e| Stop::Line(format!("[overlay] {e}")))?;
            note_present(&mut present_ms, &mut present_n, &mut present_i, &mut present_at, started.elapsed().as_secs_f32() * 1000.0);
            if got || present_due {
                gpu.note_heat_frame_advanced();
                last_present = Instant::now();
                text_memory.glass().frame.fetch_add(1, Ordering::Relaxed);
            }
        }

        let dt = place_clock.elapsed().as_secs_f32();
        place_clock = Instant::now();
        let grid = gpu.take_heat_grid();
        seat = placement.tick(grid.as_ref(), dt, false, sw, sh);
        drop(frame_pool);
    }

    for mark in marks.drain(..) {
        close_mark(mark);
    }
    gpu.destroy(&vk);
    Ok(())
}

fn load_avatar(
    manifest: &std::path::Path,
    autoload: bool,
    gpu: &mut OverlayGpu,
    vk: &VulkanContext,
) -> Result<Option<AvatarActor>, Stop> {
    match AvatarActor::load(manifest) {
        Ok(a) if a.jaw_joint.is_none() => {
            let line = format!("[avatar] jaw_joint is not a joint on {}", manifest.display());
            if autoload {
                gpu.destroy(vk);
                return Err(Stop::Line(line));
            }
            eprintln!("{line}");
            Ok(None)
        }
        Ok(a) if a.splat_count() as u32 > AVATAR_SLOTS => {
            let line = format!("[avatar] cloud has {} splats; the reserved range holds {AVATAR_SLOTS}", a.splat_count());
            if autoload {
                gpu.destroy(vk);
                return Err(Stop::Line(line));
            }
            eprintln!("{line}");
            Ok(None)
        }
        Ok(mut a) => {
            a.autoload = autoload;
            a.visible = autoload;
            a.demo_motion = autoload;
            println!(
                "[avatar] {} splats | {} joints | jaw {} | {} | {} | {}",
                a.splat_count(),
                a.rig.names.len(),
                a.rig.names[a.jaw_joint.unwrap_or(0)],
                a.binding.fingerprint(),
                manifest.display(),
                if autoload { "AUTOLOAD: visible with demo motion" } else { "idle: appears when a presence is spawned" }
            );
            Ok(Some(a))
        }
        Err(e) => {
            let line = format!("[avatar] failed to load {}: {e}", manifest.display());
            if autoload {
                gpu.destroy(vk);
                return Err(Stop::Line(line));
            }
            eprintln!("{line}");
            eprintln!("[avatar] continuing without an avatar body; spawnPresence will report avatar:false");
            Ok(None)
        }
    }
}

fn load_expand(vk: &VulkanContext, pipeline: &SplatPipeline, avatar: Option<&mut AvatarActor>) -> Option<AvatarExpand> {
    let actor = avatar?;
    match AvatarExpand::new(vk, pipeline, actor) {
        Ok(mut ex) => {
            match ex.check(actor, pipeline) {
                Ok(report) => {
                    ex.set_live(true);
                    println!("[avatar] gpu expand on: {report}");
                }
                Err(e) => eprintln!("[avatar] gpu expand check failed, CPU path stays: {e}"),
            }
            Some(ex)
        }
        Err(e) => {
            eprintln!("[avatar] gpu expand unavailable, CPU path stays: {e}");
            None
        }
    }
}

struct Geom {
    x: f64,
    y: f64,
    h_pt: f64,
    scale: f64,
    px_w: u32,
    px_h: u32,
}

fn screen_geom(screen: *mut c_void) -> Geom {
    let frame = send_rect(screen, sel("frame"));
    let mut scale = send0::<f64>(screen, sel("backingScaleFactor"));
    if !scale.is_finite() || scale <= 0.0 {
        scale = 1.0;
    }
    Geom {
        x: frame.origin.x,
        y: frame.origin.y,
        h_pt: frame.size.height,
        scale,
        px_w: (frame.size.width * scale).round().max(1.0) as u32,
        px_h: (frame.size.height * scale).round().max(1.0) as u32,
    }
}

fn ns_frame(geom: &Geom, left: i32, top: i32, side: i32) -> NsRect {
    let (x, y, w, h) = cocoa_frame(geom.x, geom.y, geom.h_pt, geom.scale, left, top, side);
    NsRect { origin: NsPoint { x, y }, size: NsSize { width: w, height: h } }
}

fn install_metal(disc: &Disc, geom: &Geom, side: i32) -> *mut c_void {
    let view = send0::<*mut c_void>(disc.panel, sel("contentView"));
    if view.is_null() {
        return std::ptr::null_mut();
    }
    let layer = send0::<*mut c_void>(cls("CAMetalLayer"), sel("layer"));
    if layer.is_null() {
        return std::ptr::null_mut();
    }
    let mut bounds = send_rect(view, sel("bounds"));
    if bounds.size.width < 1.0 || bounds.size.height < 1.0 {
        let points = side.max(1) as f64 / geom.scale;
        bounds = NsRect {
            origin: NsPoint { x: 0.0, y: 0.0 },
            size: NsSize { width: points, height: points },
        };
    }
    send1::<(), NsRect>(layer, sel("setFrame:"), bounds);
    send1::<(), u8>(layer, sel("setOpaque:"), 0);
    send1::<(), f64>(layer, sel("setContentsScale:"), geom.scale);
    send1::<(), NsSize>(layer, sel("setDrawableSize:"), NsSize { width: side as f64, height: side as f64 });
    // Layer first, then wantsLayer, so this view hosts the layer we just built.
    send1::<(), *mut c_void>(view, sel("setLayer:"), layer);
    send1::<(), u8>(view, sel("setWantsLayer:"), 1);
    layer
}

struct Disc {
    panel: *mut c_void,
}

impl Drop for Disc {
    fn drop(&mut self) {
        release_panel(self.panel);
    }
}

fn sync_marks(
    marks: &mut Vec<MarkWin>,
    geom: &Geom,
    sw: u32,
    sh: u32,
    boxes: &[(String, UvBox)],
    colors: &[(String, MarkColor)],
    aim_ids: &[String],
    held: Option<&str>,
    logged: &mut bool,
) -> [[f32; 4]; 3] {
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
    if let Some(id) = held {
        if let Some(mark) = marks.iter().find(|mark| mark.id == id) {
            let frozen = (mark.id.clone(), mark.x, mark.y, mark.w, mark.h);
            if let Some(slot) = desired.iter_mut().find(|(want, _, _, _, _)| want == id) {
                *slot = frozen;
            }
        }
    }

    let mut used = vec![false; desired.len()];
    let mut kept: Vec<(MarkWin, usize)> = Vec::new();
    for mark in marks.drain(..) {
        let hit = desired.iter().enumerate().find(|(di, (id, x, y, w, h))| {
            !used[*di] && id == &mark.id && rects_share_a_pixel(mark.x, mark.y, mark.w, mark.h, *x, *y, *w, *h)
        });
        match hit {
            Some((di, _)) => {
                used[di] = true;
                kept.push((mark, di));
            }
            None => {
                eprintln!("[highlight] {} down", mark.id);
                close_mark(mark);
            }
        }
    }
    let mut next = Vec::new();
    for (mut mark, di) in kept {
        let (_, x, y, w, h) = desired[di];
        if (mark.x, mark.y, mark.w, mark.h) != (x, y, w, h) {
            let (fx, fy, fw, fh) = mark_frame(geom, x, y, w, h);
            let rect = NsRect {
                origin: NsPoint { x: fx, y: fy },
                size: NsSize { width: fw, height: fh },
            };
            send2::<(), NsRect, u8>(mark.panel, sel("setFrame:display:"), rect, 1);
            mark.x = x;
            mark.y = y;
            mark.w = w;
            mark.h = h;
            remember(&mark);
        }
        if let Some((_, color)) = colors.iter().find(|(id, _)| id == &mark.id) {
            if mark.color != *color {
                mark.color = *color;
                tint_panel(mark.panel, *color);
            }
        }
        next.push(mark);
    }
    for (di, (id, x, y, w, h)) in desired.iter().enumerate() {
        if used[di] {
            continue;
        }
        match spawn_mark(geom, id, *x, *y, *w, *h, color_of(colors, id)) {
            Ok(mark) => next.push(mark),
            Err(e) if !*logged => {
                eprintln!("[highlight] {e}");
                *logged = true;
            }
            Err(_) => {}
        }
    }
    *marks = next;
    aim_heat_rects(&measured, aim_ids)
}

fn color_of(colors: &[(String, MarkColor)], id: &str) -> MarkColor {
    colors.iter().find(|(want, _)| want == id).map(|(_, color)| *color).unwrap_or(MarkColor::Yellow)
}

fn spawn_mark(geom: &Geom, id: &str, x: i32, y: i32, w: i32, h: i32, color: MarkColor) -> Result<MarkWin, String> {
    let (fx, fy, fw, fh) = mark_frame(geom, x, y, w, h);
    let rect = NsRect { origin: NsPoint { x: fx, y: fy }, size: NsSize { width: fw, height: fh } };
    let panel = make_panel(rect, MARK_LEVEL, false);
    if panel.is_null() {
        return Err("mark panel was not created".into());
    }
    let class = mark_view_class();
    if class.is_null() {
        release_panel(panel);
        return Err("mark view class was not registered".into());
    }
    let view = send0::<*mut c_void>(class, sel("alloc"));
    let view = send1::<*mut c_void, NsRect>(view, sel("initWithFrame:"), NsRect {
        origin: NsPoint { x: 0.0, y: 0.0 },
        size: NsSize { width: fw, height: fh },
    });
    send1::<(), *mut c_void>(panel, sel("setContentView:"), view);
    let area = send0::<*mut c_void>(cls("NSTrackingArea"), sel("alloc"));
    let area = send4::<*mut c_void, NsRect, usize, *mut c_void, *mut c_void>(
        area,
        sel("initWithRect:options:owner:userInfo:"),
        NsRect { origin: NsPoint { x: 0.0, y: 0.0 }, size: NsSize { width: 0.0, height: 0.0 } },
        TRACKING,
        view,
        std::ptr::null_mut(),
    );
    send1::<(), *mut c_void>(view, sel("addTrackingArea:"), area);
    send0::<()>(area, sel("release"));
    send0::<()>(view, sel("release"));
    tint_panel(panel, color);
    let generation = NEXT_GEN.fetch_add(1, Ordering::Relaxed);
    let mark = MarkWin { id: id.to_string(), generation, x, y, w, h, color, panel };
    remember(&mark);
    // The view pointer is the map key. Content view is the one we installed.
    send0::<()>(panel, sel("orderFrontRegardless"));
    Ok(mark)
}

fn mark_frame(geom: &Geom, x: i32, y: i32, w: i32, h: i32) -> (f64, f64, f64, f64) {
    let scale = geom.scale;
    let width = w.max(1) as f64 / scale;
    let height = h.max(1) as f64 / scale;
    let origin_x = geom.x + x as f64 / scale;
    let origin_y = geom.y + geom.h_pt - y as f64 / scale - height;
    (origin_x, origin_y, width, height)
}

fn remember(mark: &MarkWin) {
    let view = send0::<*mut c_void>(mark.panel, sel("contentView"));
    if view.is_null() {
        return;
    }
    HITS.lock().expect("mark table").insert(view as usize, Hit {
        id: mark.id.clone(),
        generation: mark.generation,
        x: mark.x,
        y: mark.y,
        w: mark.w,
        h: mark.h,
    });
}

fn close_mark(mark: MarkWin) {
    let view = send0::<*mut c_void>(mark.panel, sel("contentView"));
    if !view.is_null() {
        HITS.lock().expect("mark table").remove(&(view as usize));
    }
    release_panel(mark.panel);
}

fn tint_panel(panel: *mut c_void, color: MarkColor) {
    let (b, g, r) = color.factors();
    let ns = send4::<*mut c_void, f64, f64, f64, f64>(
        cls("NSColor"),
        sel("colorWithRed:green:blue:alpha:"),
        r as f64,
        g as f64,
        b as f64,
        0.34,
    );
    send1::<(), *mut c_void>(panel, sel("setBackgroundColor:"), ns);
}

fn make_panel(rect: NsRect, level: isize, ignore_mouse: bool) -> *mut c_void {
    let panel = send0::<*mut c_void>(cls("NSPanel"), sel("alloc"));
    if panel.is_null() {
        return std::ptr::null_mut();
    }
    let panel = send4::<*mut c_void, NsRect, usize, usize, u8>(
        panel,
        sel("initWithContentRect:styleMask:backing:defer:"),
        rect,
        NONACTIVATING,
        BUFFERED,
        0,
    );
    if panel.is_null() {
        return std::ptr::null_mut();
    }
    let clear = send0::<*mut c_void>(cls("NSColor"), sel("clearColor"));
    send1::<(), *mut c_void>(panel, sel("setBackgroundColor:"), clear);
    send1::<(), u8>(panel, sel("setOpaque:"), 0);
    send1::<(), u8>(panel, sel("setHasShadow:"), 0);
    send1::<(), u8>(panel, sel("setIgnoresMouseEvents:"), if ignore_mouse { 1 } else { 0 });
    send1::<(), u8>(panel, sel("setHidesOnDeactivate:"), 0);
    send1::<(), u8>(panel, sel("setFloatingPanel:"), 1);
    send1::<(), u8>(panel, sel("setBecomesKeyOnlyIfNeeded:"), 1);
    send1::<(), u8>(panel, sel("setReleasedWhenClosed:"), 0);
    send1::<(), isize>(panel, sel("setLevel:"), level);
    send1::<(), usize>(panel, sel("setCollectionBehavior:"), COLLECTION);
    panel
}

fn release_panel(panel: *mut c_void) {
    if panel.is_null() {
        return;
    }
    send0::<()>(panel, sel("close"));
    send0::<()>(panel, sel("release"));
}

fn pump_events(app: *mut c_void) {
    let until = send1::<*mut c_void, f64>(cls("NSDate"), sel("dateWithTimeIntervalSinceNow:"), 0.016);
    let mode = ns_string("kCFRunLoopDefaultMode");
    loop {
        let event = send4::<*mut c_void, usize, *mut c_void, *mut c_void, u8>(
            app,
            sel("nextEventMatchingMask:untilDate:inMode:dequeue:"),
            usize::MAX,
            until,
            mode,
            1,
        );
        if event.is_null() {
            break;
        }
        send1::<(), *mut c_void>(app, sel("sendEvent:"), event);
    }
}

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

fn hit_of(view: *mut c_void) -> Option<Hit> {
    HITS.lock().expect("mark table").get(&(view as usize)).cloned()
}

fn push_click(view: *mut c_void, event: *mut c_void, down: bool) {
    let Some(hit) = hit_of(view) else { return };
    let window = send0::<*mut c_void>(view, sel("window"));
    let (x, y) = event_px(window, event).unwrap_or((hit.x, hit.y));
    let mut queue = IN.lock().expect("mark input");
    if down {
        queue.push(MacIn::Row(RowInput::Press { x, y }));
    } else {
        queue.push(MacIn::Row(RowInput::Release { x, y }));
    }
    queue.push(MacIn::Tint(TintSample {
        down,
        button: BTN_LEFT,
        ts_ms: crate::socket::now_ms(),
        mark: Some(TintMark { id: hit.id, generation: hit.generation }),
    }));
}

fn event_px(window: *mut c_void, event: *mut c_void) -> Option<(i32, i32)> {
    if window.is_null() || event.is_null() {
        return None;
    }
    let local = send0::<NsPoint>(event, sel("locationInWindow"));
    let global = send1::<NsPoint, NsPoint>(window, sel("convertPointToScreen:"), local);
    let mut screen = send0::<*mut c_void>(window, sel("screen"));
    if screen.is_null() {
        screen = send0(cls("NSScreen"), sel("mainScreen"));
    }
    if screen.is_null() {
        return None;
    }
    let geom = screen_geom(screen);
    Some(top_left_px(geom.x, geom.y, geom.h_pt, geom.scale, global.x, global.y))
}

unsafe extern "C" fn mark_down(this: *mut c_void, _cmd: *mut c_void, event: *mut c_void) {
    push_click(this, event, true);
}

unsafe extern "C" fn mark_up(this: *mut c_void, _cmd: *mut c_void, event: *mut c_void) {
    push_click(this, event, false);
}

unsafe extern "C" fn mark_enter(this: *mut c_void, _cmd: *mut c_void, _event: *mut c_void) {
    let Some(hit) = hit_of(this) else { return };
    IN.lock().expect("mark input").push(MacIn::Row(RowInput::Enter {
        phrase_id: hit.id,
        x: hit.x,
        y: hit.y,
        w: hit.w,
        h: hit.h,
    }));
}

unsafe extern "C" fn mark_exit(this: *mut c_void, _cmd: *mut c_void, _event: *mut c_void) {
    if hit_of(this).is_none() {
        return;
    }
    IN.lock().expect("mark input").push(MacIn::Row(RowInput::Pointer { inside: false }));
}

unsafe extern "C" fn accepts_no(_this: *mut c_void, _cmd: *mut c_void) -> u8 {
    0
}

fn mark_view_class() -> *mut c_void {
    static ONCE: Once = Once::new();
    static CLASS: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    ONCE.call_once(|| {
        let name = CString::new("PresenceMarkView").unwrap();
        let pair = unsafe { objc_allocateClassPair(cls("NSView"), name.as_ptr(), 0) };
        let class = if pair.is_null() {
            cls("PresenceMarkView")
        } else {
            unsafe {
                class_addMethod(pair, sel("mouseDown:"), mark_down as *const (), c"v@:@".as_ptr());
                class_addMethod(pair, sel("mouseUp:"), mark_up as *const (), c"v@:@".as_ptr());
                class_addMethod(pair, sel("mouseEntered:"), mark_enter as *const (), c"v@:@".as_ptr());
                class_addMethod(pair, sel("mouseExited:"), mark_exit as *const (), c"v@:@".as_ptr());
                class_addMethod(pair, sel("acceptsFirstResponder"), accepts_no as *const (), c"c@:".as_ptr());
                objc_registerClassPair(pair);
            }
            pair
        };
        CLASS.store(class, Ordering::SeqCst);
    });
    CLASS.load(Ordering::SeqCst)
}

fn ns_string(text: &str) -> *mut c_void {
    let c = CString::new(text).unwrap_or_else(|_| CString::new("").unwrap());
    send1(cls("NSString"), sel("stringWithUTF8String:"), c.as_ptr())
}

struct Pool(*mut c_void);

impl Pool {
    fn new() -> Self {
        let pool = send0::<*mut c_void>(cls("NSAutoreleasePool"), sel("alloc"));
        Self(send0(pool, sel("init")))
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        if !self.0.is_null() {
            send0::<()>(self.0, sel("drain"));
        }
    }
}

fn cls(name: &str) -> *mut c_void {
    let c = CString::new(name).unwrap();
    unsafe { objc_getClass(c.as_ptr()) }
}

fn sel(name: &str) -> *mut c_void {
    let c = CString::new(name).unwrap();
    unsafe { sel_registerName(c.as_ptr()) }
}

unsafe fn msg<R>(obj: *mut c_void, cmd: *mut c_void) -> R {
    let f: unsafe extern "C" fn(*mut c_void, *mut c_void) -> R = std::mem::transmute(objc_msgSend as *const ());
    f(obj, cmd)
}

fn send0<R>(obj: *mut c_void, cmd: *mut c_void) -> R {
    unsafe { msg(obj, cmd) }
}

fn send1<R, A>(obj: *mut c_void, cmd: *mut c_void, a: A) -> R {
    unsafe {
        let f: unsafe extern "C" fn(*mut c_void, *mut c_void, A) -> R = std::mem::transmute(objc_msgSend as *const ());
        f(obj, cmd, a)
    }
}

fn send2<R, A, B>(obj: *mut c_void, cmd: *mut c_void, a: A, b: B) -> R {
    unsafe {
        let f: unsafe extern "C" fn(*mut c_void, *mut c_void, A, B) -> R = std::mem::transmute(objc_msgSend as *const ());
        f(obj, cmd, a, b)
    }
}

fn send4<R, A, B, C, D>(obj: *mut c_void, cmd: *mut c_void, a: A, b: B, c: C, d: D) -> R {
    unsafe {
        let f: unsafe extern "C" fn(*mut c_void, *mut c_void, A, B, C, D) -> R =
            std::mem::transmute(objc_msgSend as *const ());
        f(obj, cmd, a, b, c, d)
    }
}

fn send_rect(obj: *mut c_void, cmd: *mut c_void) -> NsRect {
    unsafe {
        #[cfg(target_arch = "aarch64")]
        let f: unsafe extern "C" fn(*mut c_void, *mut c_void) -> NsRect = std::mem::transmute(objc_msgSend as *const ());
        #[cfg(target_arch = "x86_64")]
        let f: unsafe extern "C" fn(*mut c_void, *mut c_void) -> NsRect = std::mem::transmute(objc_msgSend_stret as *const ());
        f(obj, cmd)
    }
}

#[link(name = "objc", kind = "dylib")]
#[link(name = "Foundation", kind = "framework")]
#[link(name = "AppKit", kind = "framework")]
#[link(name = "QuartzCore", kind = "framework")]
extern "C" {
    fn objc_getClass(name: *const i8) -> *mut c_void;
    fn sel_registerName(name: *const i8) -> *mut c_void;
    fn objc_msgSend();
    #[cfg(target_arch = "x86_64")]
    fn objc_msgSend_stret();
    fn objc_allocateClassPair(superclass: *mut c_void, name: *const i8, extra: usize) -> *mut c_void;
    fn objc_registerClassPair(cls: *mut c_void);
    fn class_addMethod(cls: *mut c_void, name: *mut c_void, imp: *const (), types: *const i8) -> bool;
}
