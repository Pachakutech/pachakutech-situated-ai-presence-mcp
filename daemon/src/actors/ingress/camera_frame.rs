//! One AVFoundation picture. `WebcamMsg` stays the Linux dma-buf import.
//! This frame is packed YUYV, which is what the webcam shader already reads:
//! `.r` is Y, and `.g` is U on even x and V on odd x. Limited-range BT.601.

#![cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]

use super::frame_slot::{PIXEL_BGRA8, PIXEL_RGBA8};
use std::sync::{Arc, Mutex};

/// First picture the overlay stored. Names AVFoundation.
pub fn camera_started_line(width: u32, height: u32, bytes: usize) -> String {
    format!("[webcam] AVFoundation {width}x{height} YUYV ({bytes} bytes)")
}

/// The only line a missing camera permission prints.
pub fn camera_denied_line() -> &'static str {
    "[webcam] camera permission denied"
}

/// YUYV bytes, tightly packed, even width. Top-left, same as the buffer.
pub struct CameraFrame {
    pub width: u32,
    pub height: u32,
    pub yuyv: Vec<u8>,
}

/// Copy one camera buffer into [`CameraFrame`]. An odd width drops the last
/// column so every pair has a U and a V. Unknown formats and short buffers
/// return `None`.
pub fn yuyv_from_cv(format: u32, src: &[u8], width: u32, height: u32, stride: usize) -> Option<CameraFrame> {
    let width = width & !1;
    if width == 0 || height == 0 {
        return None;
    }
    let row = (width as usize).checked_mul(4)?;
    if stride < row {
        return None;
    }
    let need = stride.checked_mul(height as usize)?;
    if src.len() < need {
        return None;
    }
    if format != PIXEL_BGRA8 && format != PIXEL_RGBA8 {
        return None;
    }
    let mut yuyv = vec![0u8; width as usize * height as usize * 2];
    for y in 0..height as usize {
        let srow = y * stride;
        let drow = y * width as usize * 2;
        let mut x = 0usize;
        while x < width as usize {
            let (r0, g0, b0) = rgb(format, src, srow + x * 4);
            let (r1, g1, b1) = rgb(format, src, srow + (x + 1) * 4);
            let (y0, u0, v0) = yuv601(r0, g0, b0);
            let (y1, u1, v1) = yuv601(r1, g1, b1);
            let at = drow + x * 2;
            yuyv[at] = y0;
            yuyv[at + 1] = ((u0 as u16 + u1 as u16) / 2) as u8;
            yuyv[at + 2] = y1;
            yuyv[at + 3] = ((v0 as u16 + v1 as u16) / 2) as u8;
            x += 2;
        }
    }
    Some(CameraFrame { width, height, yuyv })
}

fn rgb(format: u32, src: &[u8], at: usize) -> (u8, u8, u8) {
    if format == PIXEL_RGBA8 {
        (src[at], src[at + 1], src[at + 2])
    } else {
        (src[at + 2], src[at + 1], src[at])
    }
}

/// Limited-range BT.601, the inverse of `webcam_rgb` in `screen_patch.comp`.
fn yuv601(r: u8, g: u8, b: u8) -> (u8, u8, u8) {
    let r = r as f32 / 255.0;
    let g = g as f32 / 255.0;
    let b = b as f32 / 255.0;
    let cy = 0.299 * r + 0.587 * g + 0.114 * b;
    let cu = (b - cy) / 1.772;
    let cv = (r - cy) / 1.402;
    let y = (16.0 + 219.0 * cy).round().clamp(0.0, 255.0) as u8;
    let u = (128.0 + 224.0 * cu).round().clamp(0.0, 255.0) as u8;
    let v = (128.0 + 224.0 * cv).round().clamp(0.0, 255.0) as u8;
    (y, u, v)
}

/// The shader's decode, so a test can check a pixel survives the packing.
pub fn shader_rgb(y: u8, u: u8, v: u8) -> [f32; 3] {
    let y = y as f32 / 255.0;
    let u = u as f32 / 255.0;
    let v = v as f32 / 255.0;
    let cy = (y - 16.0 / 255.0) * (255.0 / 219.0);
    let cu = (u - 128.0 / 255.0) * (255.0 / 224.0);
    let cv = (v - 128.0 / 255.0) * (255.0 / 224.0);
    [
        (cy + 1.402 * cv).clamp(0.0, 1.0),
        (cy - 0.344136 * cu - 0.714136 * cv).clamp(0.0, 1.0),
        (cy + 1.772 * cu).clamp(0.0, 1.0),
    ]
}

struct Inner {
    seq: u64,
    frame: Option<Arc<CameraFrame>>,
    closed: bool,
}

/// Latest camera picture. The capture callback publishes it. The window
/// polls it and uploads it. One consumer.
pub struct CameraSlot {
    inner: Mutex<Inner>,
}

impl CameraSlot {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Inner { seq: 0, frame: None, closed: false }),
        })
    }

    /// Store `frame`. `true` only the first time, so the log prints once.
    pub fn publish(&self, frame: CameraFrame) -> bool {
        let mut guard = self.inner.lock().unwrap_or_else(|poison| poison.into_inner());
        if guard.closed {
            return false;
        }
        let first = guard.seq == 0;
        guard.seq = guard.seq.saturating_add(1);
        guard.frame = Some(Arc::new(frame));
        first
    }

    pub fn poll(&self, seen: &mut u64) -> Option<Arc<CameraFrame>> {
        let guard = self.inner.lock().unwrap_or_else(|poison| poison.into_inner());
        if guard.closed || guard.seq == 0 || guard.seq == *seen {
            return None;
        }
        *seen = guard.seq;
        guard.frame.clone()
    }

    pub fn close(&self) {
        let mut guard = self.inner.lock().unwrap_or_else(|poison| poison.into_inner());
        guard.closed = true;
        guard.frame = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(got: [f32; 3], want: [f32; 3]) {
        for i in 0..3 {
            assert!((got[i] - want[i]).abs() < 0.02, "{got:?} vs {want:?}");
        }
    }

    #[test]
    fn a_solid_pixel_round_trips_through_the_webcam_shader() {
        let bgra = [255u8, 255, 255, 255, 255, 255, 255, 255];
        let frame = yuyv_from_cv(PIXEL_BGRA8, &bgra, 2, 1, 8).unwrap();
        assert_eq!(frame.yuyv, vec![235, 128, 235, 128]);
        near(shader_rgb(235, 128, 128), [1.0, 1.0, 1.0]);

        let black = [0u8, 0, 0, 255, 0, 0, 0, 255];
        let frame = yuyv_from_cv(PIXEL_BGRA8, &black, 2, 1, 8).unwrap();
        assert_eq!(frame.yuyv, vec![16, 128, 16, 128]);
        near(shader_rgb(16, 128, 128), [0.0, 0.0, 0.0]);

        let red = [0u8, 0, 255, 255, 0, 0, 255, 255];
        let frame = yuyv_from_cv(PIXEL_BGRA8, &red, 2, 1, 8).unwrap();
        near(shader_rgb(frame.yuyv[0], frame.yuyv[1], frame.yuyv[3]), [1.0, 0.0, 0.0]);

        let straight = [0u8, 255, 0, 255, 0, 255, 0, 255];
        let frame = yuyv_from_cv(PIXEL_RGBA8, &straight, 2, 1, 8).unwrap();
        near(shader_rgb(frame.yuyv[0], frame.yuyv[1], frame.yuyv[3]), [0.0, 1.0, 0.0]);
    }

    #[test]
    fn rows_stay_in_order_and_an_odd_column_is_dropped() {
        let mut src = vec![0u8; 3 * 4 * 2];
        src[2] = 255;
        src[6] = 255;
        src[12 + 2] = 0;
        src[12 + 1] = 255;
        src[16 + 1] = 255;
        let frame = yuyv_from_cv(PIXEL_BGRA8, &src, 3, 2, 12).unwrap();
        assert_eq!((frame.width, frame.height), (2, 2));
        assert_eq!(frame.yuyv.len(), 8);
        let top = shader_rgb(frame.yuyv[0], frame.yuyv[1], frame.yuyv[3]);
        let bottom = shader_rgb(frame.yuyv[4], frame.yuyv[5], frame.yuyv[7]);
        near(top, [1.0, 0.0, 0.0]);
        near(bottom, [0.0, 1.0, 0.0]);
        assert!(yuyv_from_cv(PIXEL_BGRA8, &[0, 0, 0, 0], 1, 1, 4).is_none());
        assert!(yuyv_from_cv(0x1111_1111, &src, 2, 1, 8).is_none());
        assert!(yuyv_from_cv(PIXEL_BGRA8, &[0, 0, 0], 2, 1, 8).is_none());
    }

    #[test]
    fn the_overlay_poll_sees_the_first_frame_once() {
        let slot = CameraSlot::new();
        let mut seen = 0u64;
        assert!(slot.poll(&mut seen).is_none());
        let frame = yuyv_from_cv(PIXEL_BGRA8, &[255, 255, 255, 255, 255, 255, 255, 255], 2, 1, 8).unwrap();
        assert!(slot.publish(frame));
        let got = slot.poll(&mut seen).unwrap();
        assert_eq!(got.yuyv, vec![235, 128, 235, 128]);
        assert!(slot.poll(&mut seen).is_none());
        assert!(!slot.publish(CameraFrame { width: 2, height: 1, yuyv: vec![1, 2, 3, 4] }));
        assert_eq!(slot.poll(&mut seen).unwrap().yuyv, vec![1, 2, 3, 4]);
        slot.close();
        assert!(slot.poll(&mut seen).is_none());
        assert!(!slot.publish(CameraFrame { width: 2, height: 1, yuyv: vec![0, 0, 0, 0] }));
    }

    #[test]
    fn the_camera_log_names_avfoundation_and_denial_is_one_line() {
        let line = camera_started_line(640, 480, 640 * 480 * 2);
        assert_eq!(line, "[webcam] AVFoundation 640x480 YUYV (614400 bytes)");
        assert_eq!(camera_denied_line(), "[webcam] camera permission denied");
    }
}
