//! The latest shared-memory frame. RGBA8, top-left origin, the shape
//! `IngressFrame` already has. One publisher, and a cursor per consumer, so
//! the reader and the heat sampler each see the frame without stealing it.

#![cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]

use super::{FrameSource, IngressFrame};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// `kCVPixelFormatType_32BGRA`. Byte 0 is B, matching the Wayland SHM swap.
pub const PIXEL_BGRA8: u32 = 0x4247_5241;
/// `kCVPixelFormatType_32RGBA`. Already the SHM byte order.
pub const PIXEL_RGBA8: u32 = 0x5247_4241;

/// Capture thread's first line. The format is the SHM frame the slot holds.
pub fn capture_started_line() -> &'static str {
    "[overlay] capture thread started (SHM mode, RGBA8)"
}

/// The only line a missing Screen Recording permission prints.
pub fn recording_denied_line() -> &'static str {
    "[overlay] screen recording denied"
}

/// First time a frame is stored for the reader.
pub fn reader_slot_line(width: u32, height: u32, bytes: usize) -> String {
    format!("[overlay] reader slot {width}x{height} RGBA8 ({bytes} bytes)")
}

/// Copy one ScreenCaptureKit buffer into an `IngressFrame`. Rows stay in
/// order: the kit's buffer is already top-left, and the SHM path is too.
/// `stride` is bytes per row and may be wider than `width * 4`.
pub fn rgba_from_cv(format: u32, src: &[u8], width: u32, height: u32, stride: usize) -> Option<IngressFrame> {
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
    let mut rgba = vec![0u8; row * height as usize];
    match format {
        PIXEL_BGRA8 => {
            for y in 0..height as usize {
                let s = y * stride;
                let d = y * row;
                for x in 0..width as usize {
                    let si = s + x * 4;
                    let di = d + x * 4;
                    rgba[di] = src[si + 2];
                    rgba[di + 1] = src[si + 1];
                    rgba[di + 2] = src[si];
                    rgba[di + 3] = src[si + 3];
                }
            }
        }
        PIXEL_RGBA8 => {
            for y in 0..height as usize {
                let s = y * stride;
                let d = y * row;
                rgba[d..d + row].copy_from_slice(&src[s..s + row]);
            }
        }
        _ => return None,
    }
    Some(IngressFrame { width, height, rgba })
}

struct Inner {
    seq: u64,
    frame: Option<Arc<IngressFrame>>,
    closed: bool,
}

/// One published frame. Each consumer keeps its own [`SlotCursor`].
pub struct FrameSlot {
    inner: Mutex<Inner>,
    wake: Condvar,
}

/// How far one consumer has read. The other consumer does not move it.
pub struct SlotCursor {
    seen: u64,
}

impl SlotCursor {
    pub fn new() -> Self {
        Self { seen: 0 }
    }
}

impl FrameSlot {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Inner { seq: 0, frame: None, closed: false }),
            wake: Condvar::new(),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poison| poison.into_inner())
    }

    /// Store `frame` and wake every waiter. `true` only for the first one.
    pub fn publish(&self, frame: IngressFrame) -> bool {
        let mut guard = self.lock();
        if guard.closed {
            return false;
        }
        let first = guard.seq == 0;
        guard.seq = guard.seq.saturating_add(1);
        guard.frame = Some(Arc::new(frame));
        self.wake.notify_all();
        first
    }

    /// Wake waiters with no further frame.
    pub fn close(&self) {
        let mut guard = self.lock();
        guard.closed = true;
        self.wake.notify_all();
    }

    /// The frame, if `cursor` has not seen this publish yet.
    pub fn poll(&self, cursor: &mut SlotCursor) -> Option<Arc<IngressFrame>> {
        let guard = self.lock();
        if guard.closed || guard.seq == cursor.seen {
            return None;
        }
        let frame = guard.frame.clone()?;
        cursor.seen = guard.seq;
        Some(frame)
    }

    /// Block until a frame this cursor has not seen, or until [`close`].
    pub fn wait(&self, cursor: &mut SlotCursor) -> Option<Arc<IngressFrame>> {
        let mut guard = self.lock();
        loop {
            if guard.closed {
                return None;
            }
            if guard.seq != cursor.seen {
                if let Some(frame) = guard.frame.clone() {
                    cursor.seen = guard.seq;
                    return Some(frame);
                }
            }
            let (next, _) = self
                .wake
                .wait_timeout(guard, Duration::from_secs(60))
                .unwrap_or_else(|poison| poison.into_inner());
            guard = next;
        }
    }
}

/// [`FrameSource`] over a [`FrameSlot`]. `Err("capture closed")` ends the reader.
pub struct SlotSource {
    slot: Arc<FrameSlot>,
    cursor: SlotCursor,
}

impl SlotSource {
    pub fn new(slot: Arc<FrameSlot>) -> Self {
        Self { slot, cursor: SlotCursor::new() }
    }
}

impl FrameSource for SlotSource {
    fn next_frame(&mut self) -> Result<Option<IngressFrame>, String> {
        match self.slot.wait(&mut self.cursor) {
            Some(frame) => Ok(Some((*frame).clone())),
            None => Err("capture closed".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bgra_pixel() -> IngressFrame {
        rgba_from_cv(PIXEL_BGRA8, &[1, 2, 3, 4], 1, 1, 4).unwrap()
    }

    #[test]
    fn a_bgra_pixel_lands_as_rgba8_and_keeps_its_row() {
        assert_eq!(PIXEL_BGRA8, u32::from_be_bytes(*b"BGRA"));
        assert_eq!(PIXEL_RGBA8, u32::from_be_bytes(*b"RGBA"));
        let one = rgba_from_cv(PIXEL_BGRA8, &[1, 2, 3, 4], 1, 1, 4).unwrap();
        assert_eq!(one.rgba, vec![3, 2, 1, 4]);
        // Width 1, stride 8: the pad bytes sit between the two rows.
        let src = [1, 2, 3, 4, 9, 9, 9, 9, 5, 6, 7, 8, 0, 0, 0, 0];
        let two = rgba_from_cv(PIXEL_BGRA8, &src, 1, 2, 8).unwrap();
        assert_eq!(two.rgba, vec![3, 2, 1, 4, 7, 6, 5, 8]);
        let straight = rgba_from_cv(PIXEL_RGBA8, &[3, 2, 1, 4], 1, 1, 4).unwrap();
        assert_eq!(straight.rgba, vec![3, 2, 1, 4]);
        assert!(rgba_from_cv(0x1111_1111, &[1, 2, 3, 4], 1, 1, 4).is_none());
        assert!(rgba_from_cv(PIXEL_BGRA8, &[1, 2, 3], 1, 1, 4).is_none());
    }

    #[test]
    fn the_reader_and_the_heat_poll_each_see_the_frame() {
        let slot = FrameSlot::new();
        let mut reader = SlotCursor::new();
        let mut heat = SlotCursor::new();
        assert!(slot.poll(&mut reader).is_none());
        assert!(slot.publish(bgra_pixel()));
        assert!(!slot.publish(IngressFrame { width: 1, height: 1, rgba: vec![9, 9, 9, 9] }));
        assert_eq!(slot.poll(&mut reader).unwrap().rgba, vec![9, 9, 9, 9]);
        assert_eq!(slot.poll(&mut heat).unwrap().rgba, vec![9, 9, 9, 9]);
        assert!(slot.poll(&mut reader).is_none());
        assert!(slot.poll(&mut heat).is_none());
        slot.close();
        assert!(!slot.publish(bgra_pixel()));
        assert!(slot.poll(&mut reader).is_none());
    }

    #[test]
    fn a_waiter_receives_the_frame_and_close_wakes_it() {
        let slot = FrameSlot::new();
        let waiting = slot.clone();
        let handle = std::thread::spawn(move || {
            let mut cursor = SlotCursor::new();
            waiting.wait(&mut cursor).map(|frame| frame.rgba.clone())
        });
        assert!(slot.publish(bgra_pixel()));
        assert_eq!(handle.join().unwrap().unwrap(), vec![3, 2, 1, 4]);

        let waiting = slot.clone();
        let handle = std::thread::spawn(move || {
            let mut cursor = SlotCursor::new();
            waiting.wait(&mut cursor)
        });
        slot.close();
        assert!(handle.join().unwrap().is_none());
    }

    #[test]
    fn the_reader_source_yields_one_owned_frame() {
        let slot = FrameSlot::new();
        let mut source = SlotSource::new(slot.clone());
        slot.publish(bgra_pixel());
        let got = source.next_frame().unwrap().unwrap();
        assert_eq!(got.rgba, vec![3, 2, 1, 4]);
        slot.close();
        let mut source = SlotSource::new(slot);
        match source.next_frame() {
            Err(error) => assert_eq!(error, "capture closed"),
            Ok(_) => panic!("a closed slot still yielded a frame"),
        }
    }

    #[test]
    fn the_capture_log_names_shm_mode_and_rgba8() {
        let started = capture_started_line();
        assert!(started.contains("capture thread started (SHM mode, RGBA8)"));
        assert!(started.contains("RGBA8"));
        assert_eq!(recording_denied_line(), "[overlay] screen recording denied");
        assert_eq!(
            reader_slot_line(1920, 1080, 1920 * 1080 * 4),
            "[overlay] reader slot 1920x1080 RGBA8 (8294400 bytes)"
        );
    }
}
