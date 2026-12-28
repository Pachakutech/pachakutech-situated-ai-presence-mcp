//! AVFoundation fills the webcam slot. A denied camera permission prints one
//! line and does not start a session. The window still orders front. The
//! overlay prints the AVFoundation line once it has taken a frame.

use crate::actors::ingress::camera_frame::{camera_denied_line, yuyv_from_cv, CameraFrame, CameraSlot};
use crate::actors::ingress::frame_slot::{PIXEL_BGRA8, PIXEL_RGBA8};
use std::ffi::{CStr, CString};
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// `BLOCK_IS_GLOBAL`. The grant callback captures nothing.
const BLOCK_IS_GLOBAL: i32 = 1 << 28;
/// `kCVPixelBufferLock_ReadOnly`.
const LOCK_READ: u64 = 1;

struct Sink {
    slot: Arc<CameraSlot>,
    last: Option<Instant>,
}

static SINK: Mutex<Option<Sink>> = Mutex::new(None);
static GATE: Mutex<()> = Mutex::new(());
static STOP: AtomicBool = AtomicBool::new(false);
static STOPPED: AtomicBool = AtomicBool::new(false);
static DENIED: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
static SESSION: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static OUTPUT: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static DELEGATE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static QUEUE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

/// Held by the window so shutdown calls `stopRunning`.
pub struct Session;

impl Drop for Session {
    fn drop(&mut self) {
        stop();
    }
}

/// Ask for the camera. `false` means permission was refused, or AVFoundation
/// is missing: one line is already printed, and no session is started.
/// Not-determined returns `true` while the system dialog is up. The callback
/// starts the session, so this function does not wait on it.
pub fn open(slot: Arc<CameraSlot>) -> (bool, Session) {
    STOP.store(false, Ordering::SeqCst);
    {
        let mut guard = lock_sink();
        *guard = Some(Sink { slot, last: None });
    }
    if cls("AVCaptureDevice").is_null() {
        fail_once("[webcam] AVFoundation is not available");
        return (false, Session);
    }
    match auth_status() {
        1 | 2 => {
            deny_once();
            (false, Session)
        }
        3 => {
            spawn_session();
            (true, Session)
        }
        0 => {
            request_access();
            (true, Session)
        }
        status => {
            fail_once(&format!("[webcam] camera authorization status {status}"));
            (false, Session)
        }
    }
}

fn stop() {
    if STOPPED.swap(true, Ordering::SeqCst) {
        return;
    }
    STOP.store(true, Ordering::SeqCst);
    let _gate = lock_gate();
    let session = SESSION.swap(std::ptr::null_mut(), Ordering::SeqCst);
    // The output, delegate, and queue stay. A callback may still be in the copy.
    let _kept = (OUTPUT.load(Ordering::SeqCst), DELEGATE.load(Ordering::SeqCst), QUEUE.load(Ordering::SeqCst));
    if !session.is_null() {
        send0::<()>(session, sel("stopRunning"));
    }
    if let Some(sink) = lock_sink().take() {
        sink.slot.close();
    }
}

fn deny_once() {
    if !DENIED.swap(true, Ordering::SeqCst) {
        eprintln!("{}", camera_denied_line());
    }
}

fn fail_once(line: &str) {
    static ONCE: AtomicBool = AtomicBool::new(false);
    if !ONCE.swap(true, Ordering::SeqCst) {
        eprintln!("{line}");
    }
}

fn lock_sink() -> std::sync::MutexGuard<'static, Option<Sink>> {
    SINK.lock().unwrap_or_else(|poison| poison.into_inner())
}

fn lock_gate() -> std::sync::MutexGuard<'static, ()> {
    GATE.lock().unwrap_or_else(|poison| poison.into_inner())
}

fn auth_status() -> i64 {
    send1(cls("AVCaptureDevice"), sel("authorizationStatusForMediaType:"), media_type())
}

fn request_access() {
    send2::<(), *mut c_void, *mut c_void>(
        cls("AVCaptureDevice"),
        sel("requestAccessForMediaType:completionHandler:"),
        media_type(),
        grant_block(),
    );
}

fn spawn_session() {
    let spawned = std::thread::Builder::new().name("presence-camera".into()).spawn(|| {
        let _pool = Pool::new();
        start_session();
    });
    if spawned.is_err() {
        fail_once("[webcam] camera thread failed to start");
    }
}

/// `startRunning` blocks, so the authorized path runs on `presence-camera`
/// and the grant path runs on the callback queue. Neither is the window thread.
fn start_session() {
    let _gate = lock_gate();
    if STOP.load(Ordering::SeqCst) || STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let session = match build_session() {
        Ok(session) => session,
        Err(line) => {
            fail_once(&line);
            return;
        }
    };
    SESSION.store(session, Ordering::SeqCst);
    if STOP.load(Ordering::SeqCst) {
        return;
    }
    send0::<()>(session, sel("startRunning"));
}

fn build_session() -> Result<*mut c_void, String> {
    let device_cls = class_or("AVCaptureDevice")?;
    class_or("AVCaptureDeviceInput")?;
    class_or("AVCaptureVideoDataOutput")?;
    let session_cls = class_or("AVCaptureSession")?;
    let device = send1::<*mut c_void, *mut c_void>(device_cls, sel("defaultDeviceWithMediaType:"), media_type());
    if device.is_null() {
        return Err("[webcam] AVFoundation: no camera".into());
    }
    let session = send0::<*mut c_void>(send0(session_cls, sel("alloc")), sel("init"));
    if session.is_null() {
        return Err("[webcam] AVCaptureSession failed".into());
    }
    send0::<()>(session, sel("beginConfiguration"));
    let preset = ns_string("AVCaptureSessionPreset640x480");
    let can_preset: u8 = send1(session, sel("canSetSessionPreset:"), preset);
    if can_preset != 0 {
        send1::<(), *mut c_void>(session, sel("setSessionPreset:"), preset);
    }
    let mut error = std::ptr::null_mut();
    let input = send2::<*mut c_void, *mut c_void, *mut *mut c_void>(
        cls("AVCaptureDeviceInput"),
        sel("deviceInputWithDevice:error:"),
        device,
        &mut error,
    );
    if input.is_null() {
        return Err(error_line(error));
    }
    let can_input: u8 = send1(session, sel("canAddInput:"), input);
    if can_input == 0 {
        return Err("[webcam] the camera input could not be added".into());
    }
    send1::<(), *mut c_void>(session, sel("addInput:"), input);

    let output = send0::<*mut c_void>(send0(cls("AVCaptureVideoDataOutput"), sel("alloc")), sel("init"));
    if output.is_null() {
        return Err("[webcam] AVCaptureVideoDataOutput failed".into());
    }
    send1::<(), u8>(output, sel("setAlwaysDiscardsLateVideoFrames:"), 1);
    let key = ns_string("PixelFormatType");
    let number = send1::<*mut c_void, u32>(cls("NSNumber"), sel("numberWithUnsignedInt:"), PIXEL_BGRA8);
    let settings = send2::<*mut c_void, *mut c_void, *mut c_void>(
        cls("NSDictionary"),
        sel("dictionaryWithObject:forKey:"),
        number,
        key,
    );
    send1::<(), *mut c_void>(output, sel("setVideoSettings:"), settings);
    let delegate = send0::<*mut c_void>(send0(output_class(), sel("alloc")), sel("init"));
    if delegate.is_null() {
        return Err("[webcam] camera output could not be built".into());
    }
    let queue = unsafe { dispatch_queue_create(c"presence.camera".as_ptr(), std::ptr::null()) };
    if queue.is_null() {
        return Err("[webcam] camera queue failed".into());
    }
    send2::<(), *mut c_void, *mut c_void>(output, sel("setSampleBufferDelegate:queue:"), delegate, queue);
    let can_output: u8 = send1(session, sel("canAddOutput:"), output);
    if can_output == 0 {
        return Err("[webcam] the camera output could not be added".into());
    }
    send1::<(), *mut c_void>(session, sel("addOutput:"), output);
    send0::<()>(session, sel("commitConfiguration"));
    OUTPUT.store(output, Ordering::SeqCst);
    DELEGATE.store(delegate, Ordering::SeqCst);
    QUEUE.store(queue, Ordering::SeqCst);
    Ok(session)
}

fn class_or(name: &str) -> Result<*mut c_void, String> {
    let class = cls(name);
    if class.is_null() {
        Err("[webcam] AVFoundation is not available".into())
    } else {
        Ok(class)
    }
}

fn error_line(error: *mut c_void) -> String {
    if error.is_null() {
        return "[webcam] the camera input could not be opened".into();
    }
    let desc: *mut c_void = send0(error, sel("localizedDescription"));
    if desc.is_null() {
        return "[webcam] the camera input could not be opened".into();
    }
    let bytes: *const i8 = send0(desc, sel("UTF8String"));
    if bytes.is_null() {
        return "[webcam] the camera input could not be opened".into();
    }
    let msg = unsafe { CStr::from_ptr(bytes) }.to_string_lossy();
    format!("[webcam] {msg}")
}

fn media_type() -> *mut c_void {
    ns_string("vide")
}

fn output_class() -> *mut c_void {
    static CLASS: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let name = CString::new("PresenceCameraOutput").unwrap();
        let pair = unsafe { objc_allocateClassPair(cls("NSObject"), name.as_ptr(), 0) };
        if pair.is_null() {
            return;
        }
        unsafe {
            class_addMethod(
                pair,
                sel("captureOutput:didOutputSampleBuffer:fromConnection:"),
                on_sample as *const (),
                c"v@:@@@".as_ptr(),
            );
            let proto = objc_getProtocol(c"AVCaptureVideoDataOutputSampleBufferDelegate".as_ptr());
            if !proto.is_null() {
                class_addProtocol(pair, proto);
            }
            objc_registerClassPair(pair);
        }
        CLASS.store(pair, Ordering::SeqCst);
    });
    CLASS.load(Ordering::SeqCst)
}

fn grant_block() -> *mut c_void {
    static READY: std::sync::Once = std::sync::Once::new();
    static BLOCK: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    READY.call_once(|| {
        let desc = Box::leak(Box::new(BlockDesc {
            reserved: 0,
            size: std::mem::size_of::<GrantBlock>(),
        }));
        let block = Box::leak(Box::new(GrantBlock {
            isa: unsafe { &_NSConcreteGlobalBlock as *const c_void },
            flags: BLOCK_IS_GLOBAL,
            reserved: 0,
            invoke: on_grant,
            descriptor: desc,
        }));
        BLOCK.store(block as *mut c_void, Ordering::SeqCst);
    });
    BLOCK.load(Ordering::SeqCst)
}

unsafe extern "C" fn on_grant(_block: *mut GrantBlock, granted: u8) {
    let _pool = Pool::new();
    if STOP.load(Ordering::SeqCst) {
        return;
    }
    if granted == 0 {
        deny_once();
        return;
    }
    start_session();
}

unsafe extern "C" fn on_sample(
    _this: *mut c_void,
    _cmd: *mut c_void,
    _output: *mut c_void,
    sample: *mut c_void,
    _connection: *mut c_void,
) {
    if STOP.load(Ordering::Relaxed) || sample.is_null() {
        return;
    }
    if CMSampleBufferIsValid(sample) == 0 {
        return;
    }
    let image = CMSampleBufferGetImageBuffer(sample);
    if image.is_null() {
        return;
    }
    let slot = {
        let mut guard = lock_sink();
        let Some(sink) = guard.as_mut() else { return };
        let now = Instant::now();
        if sink.last.is_some_and(|last| now.duration_since(last) < Duration::from_millis(100)) {
            return;
        }
        sink.last = Some(now);
        sink.slot.clone()
    };
    let format = CVPixelBufferGetPixelFormatType(image);
    if format != PIXEL_BGRA8 && format != PIXEL_RGBA8 {
        static ONCE: AtomicBool = AtomicBool::new(false);
        if !ONCE.swap(true, Ordering::Relaxed) {
            eprintln!("[webcam] pixel format 0x{format:08X}");
        }
        return;
    }
    if CVPixelBufferLockBaseAddress(image, LOCK_READ) != 0 {
        return;
    }
    let frame = packed_frame(image, format);
    CVPixelBufferUnlockBaseAddress(image, LOCK_READ);
    let Some(frame) = frame else { return };
    slot.publish(frame);
}

fn packed_frame(image: *mut c_void, format: u32) -> Option<CameraFrame> {
    let width = unsafe { CVPixelBufferGetWidth(image) };
    let height = unsafe { CVPixelBufferGetHeight(image) };
    let stride = unsafe { CVPixelBufferGetBytesPerRow(image) };
    if width == 0 || height == 0 || width > u32::MAX as usize || height > u32::MAX as usize {
        return None;
    }
    let nbytes = stride.checked_mul(height)?;
    let base = unsafe { CVPixelBufferGetBaseAddress(image) };
    if base.is_null() || nbytes == 0 {
        return None;
    }
    let src = unsafe { std::slice::from_raw_parts(base as *const u8, nbytes) };
    yuyv_from_cv(format, src, width as u32, height as u32, stride)
}

#[repr(C)]
struct BlockDesc {
    reserved: usize,
    size: usize,
}

#[repr(C)]
struct GrantBlock {
    isa: *const c_void,
    flags: i32,
    reserved: i32,
    invoke: unsafe extern "C" fn(*mut GrantBlock, u8),
    descriptor: *const BlockDesc,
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

fn ns_string(text: &str) -> *mut c_void {
    let c = CString::new(text).unwrap_or_else(|_| CString::new("").unwrap());
    send1(cls("NSString"), sel("stringWithUTF8String:"), c.as_ptr())
}

fn cls(name: &str) -> *mut c_void {
    let c = CString::new(name).unwrap();
    unsafe { objc_getClass(c.as_ptr()) }
}

fn sel(name: &str) -> *mut c_void {
    let c = CString::new(name).unwrap();
    unsafe { sel_registerName(c.as_ptr()) }
}

fn send0<R>(obj: *mut c_void, cmd: *mut c_void) -> R {
    unsafe {
        let f: unsafe extern "C" fn(*mut c_void, *mut c_void) -> R = std::mem::transmute(objc_msgSend as *const ());
        f(obj, cmd)
    }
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

#[link(name = "objc", kind = "dylib")]
#[link(name = "Foundation", kind = "framework")]
#[link(name = "AVFoundation", kind = "framework")]
#[link(name = "CoreVideo", kind = "framework")]
#[link(name = "CoreMedia", kind = "framework")]
#[allow(non_snake_case)]
extern "C" {
    static _NSConcreteGlobalBlock: c_void;
    fn objc_getClass(name: *const i8) -> *mut c_void;
    fn sel_registerName(name: *const i8) -> *mut c_void;
    fn objc_msgSend();
    fn objc_allocateClassPair(superclass: *mut c_void, name: *const i8, extra: usize) -> *mut c_void;
    fn objc_registerClassPair(cls: *mut c_void);
    fn objc_getProtocol(name: *const i8) -> *mut c_void;
    fn class_addMethod(cls: *mut c_void, name: *mut c_void, imp: *const (), types: *const i8) -> bool;
    fn class_addProtocol(cls: *mut c_void, protocol: *mut c_void) -> bool;
    fn CMSampleBufferIsValid(sample: *mut c_void) -> u8;
    fn CMSampleBufferGetImageBuffer(sample: *mut c_void) -> *mut c_void;
    fn CVPixelBufferLockBaseAddress(buf: *mut c_void, flags: u64) -> i32;
    fn CVPixelBufferUnlockBaseAddress(buf: *mut c_void, flags: u64) -> i32;
    fn CVPixelBufferGetBaseAddress(buf: *mut c_void) -> *mut c_void;
    fn CVPixelBufferGetBytesPerRow(buf: *mut c_void) -> usize;
    fn CVPixelBufferGetWidth(buf: *mut c_void) -> usize;
    fn CVPixelBufferGetHeight(buf: *mut c_void) -> usize;
    fn CVPixelBufferGetPixelFormatType(buf: *mut c_void) -> u32;
    fn dispatch_queue_create(label: *const i8, attr: *const c_void) -> *mut c_void;
}
