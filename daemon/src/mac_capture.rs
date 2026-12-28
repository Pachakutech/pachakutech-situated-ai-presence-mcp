//! ScreenCaptureKit fills the shared-memory frame. The display is the one
//! that holds the figure. A denied Screen Recording permission prints one
//! line and leaves the disc to draw. The output object stays alive for the
//! process: a stream does not always keep it.

use crate::actors::ingress::frame_slot::{
    capture_started_line, reader_slot_line, rgba_from_cv, recording_denied_line, FrameSlot, PIXEL_BGRA8, PIXEL_RGBA8,
};
use std::ffi::{CStr, CString};
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const ANSWER_NS: i64 = 5_000_000_000;
/// `kCVPixelBufferLock_ReadOnly`.
const LOCK_READ: u64 = 1;

struct Sink {
    slot: Arc<FrameSlot>,
    last: Option<Instant>,
}

static SINK: Mutex<Option<Sink>> = Mutex::new(None);
static STOP: AtomicBool = AtomicBool::new(false);
static STOPPED: AtomicBool = AtomicBool::new(false);
static OUTPUT: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static STREAM: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

/// Drops into [`stop`]. Held by the window loop so a shutdown closes the slot.
pub struct Session;

impl Drop for Session {
    fn drop(&mut self) {
        stop();
    }
}

/// Ask for Screen Recording, then start the capture thread. `false` means the
/// permission was refused, or the display could not be named: one line is
/// already printed, and no thread is running.
pub fn open(screen: *mut c_void, px_w: u32, px_h: u32, slot: Arc<FrameSlot>) -> (bool, Session) {
    if unsafe { CGRequestScreenCaptureAccess() } == 0 {
        eprintln!("{}", recording_denied_line());
        return (false, Session);
    }
    let Some(display_id) = screen_display_id(screen) else {
        eprintln!("[overlay] capture: the figure's display has no id");
        return (false, Session);
    };
    {
        let mut guard = lock_sink();
        *guard = Some(Sink { slot: slot.clone(), last: None });
    }
    let for_thread = slot.clone();
    let spawned = std::thread::Builder::new().name("presence-capture".into()).spawn(move || {
        let _pool = Pool::new();
        match bring_up(display_id, px_w, px_h) {
            Ok(()) => println!("{}", capture_started_line()),
            Err(line) => fail_once(&for_thread, &line),
        }
    });
    if spawned.is_err() {
        fail_once(&slot, "[overlay] capture thread failed to start");
        return (false, Session);
    }
    (true, Session)
}

/// Stop publishing. The stream itself ends when the process does. Safe to
/// call more than once.
pub fn stop() {
    if STOPPED.swap(true, Ordering::SeqCst) {
        return;
    }
    STOP.store(true, Ordering::SeqCst);
    // Kept so the callback's output object is not released under it. The
    // process exit reclaims the stream.
    let _kept = (STREAM.load(Ordering::SeqCst), OUTPUT.load(Ordering::SeqCst));
    let mut guard = lock_sink();
    if let Some(sink) = guard.take() {
        sink.slot.close();
    }
}

fn fail_once(slot: &FrameSlot, line: &str) {
    static ONCE: AtomicBool = AtomicBool::new(false);
    if !ONCE.swap(true, Ordering::SeqCst) {
        eprintln!("{line}");
    }
    STOP.store(true, Ordering::SeqCst);
    slot.close();
}

fn lock_sink() -> std::sync::MutexGuard<'static, Option<Sink>> {
    SINK.lock().unwrap_or_else(|poison| poison.into_inner())
}

fn bring_up(display_id: u32, px_w: u32, px_h: u32) -> Result<(), String> {
    let share_cls = class_or_err("SCShareableContent")?;
    class_or_err("SCContentFilter")?;
    class_or_err("SCStreamConfiguration")?;
    class_or_err("SCStream")?;
    let (content, share_err) = fetch_shareable(share_cls)?;
    if content.is_null() {
        let line = error_line("[overlay] capture", share_err);
        release(share_err);
        return Err(line);
    }
    release(share_err);
    let display = find_display(content, display_id);
    release(content);
    if display.is_null() {
        return Err("[overlay] capture: the figure's display is not shareable".into());
    }
    let built = match build_stream(display, px_w, px_h) {
        Ok(built) => built,
        Err(err) => {
            release(display);
            return Err(err);
        }
    };
    release(display);
    match start_stream(built.stream) {
        Ok(()) => {
            OUTPUT.store(built.output, Ordering::SeqCst);
            STREAM.store(built.stream, Ordering::SeqCst);
            release(built.filter);
            release(built.config);
            Ok(())
        }
        Err(err) => {
            release(built.stream);
            release(built.output);
            release(built.filter);
            release(built.config);
            Err(err)
        }
    }
}

struct Built {
    stream: *mut c_void,
    output: *mut c_void,
    filter: *mut c_void,
    config: *mut c_void,
}

fn build_stream(display: *mut c_void, px_w: u32, px_h: u32) -> Result<Built, String> {
    let empty = send0::<*mut c_void>(cls("NSArray"), sel("array"));
    let filter = send2(
        send0::<*mut c_void>(cls("SCContentFilter"), sel("alloc")),
        sel("initWithDisplay:excludingWindows:"),
        display,
        empty,
    );
    if filter.is_null() {
        return Err("[overlay] capture: no content filter".into());
    }
    let config = send0(send0::<*mut c_void>(cls("SCStreamConfiguration"), sel("alloc")), sel("init"));
    if config.is_null() {
        release(filter);
        return Err("[overlay] capture: no stream configuration".into());
    }
    send1::<(), usize>(config, sel("setWidth:"), px_w.max(1) as usize);
    send1::<(), usize>(config, sel("setHeight:"), px_h.max(1) as usize);
    send1::<(), u32>(config, sel("setPixelFormat:"), PIXEL_BGRA8);
    send1::<(), u8>(config, sel("setShowsCursor:"), 1);

    let output_cls = output_class();
    if output_cls.is_null() {
        release(filter);
        release(config);
        return Err("[overlay] capture: no stream output".into());
    }
    let output: *mut c_void = send0(send0::<*mut c_void>(output_cls, sel("alloc")), sel("init"));
    if output.is_null() {
        release(filter);
        release(config);
        return Err("[overlay] capture: no stream output".into());
    }
    let label = CString::new("presence.capture").unwrap();
    let queue = unsafe { dispatch_queue_create(label.as_ptr(), std::ptr::null()) };
    let stream = send3(
        send0::<*mut c_void>(cls("SCStream"), sel("alloc")),
        sel("initWithFilter:configuration:delegate:"),
        filter,
        config,
        output,
    );
    if stream.is_null() {
        release(output);
        release(filter);
        release(config);
        return Err("[overlay] capture: no stream".into());
    }
    let mut ns_error: *mut c_void = std::ptr::null_mut();
    let ok: u8 = send4(
        stream,
        sel("addStreamOutput:type:sampleHandlerQueue:error:"),
        output,
        0isize,
        queue,
        &mut ns_error,
    );
    if ok == 0 {
        let line = error_line("[overlay] capture", ns_error);
        release(stream);
        release(output);
        release(filter);
        release(config);
        return Err(line);
    }
    Ok(Built { stream, output, filter, config })
}

fn start_stream(stream: *mut c_void) -> Result<(), String> {
    let (error, answered) = fetch_start(stream)?;
    if !answered {
        release(error);
        return Err("[overlay] capture: screencapturekit did not answer".into());
    }
    if error.is_null() {
        return Ok(());
    }
    let line = error_line("[overlay] capture", error);
    release(error);
    Err(line)
}

fn fetch_shareable(class: *mut c_void) -> Result<(*mut c_void, *mut c_void), String> {
    let hold = Hold::share()?;
    let _descriptor = hold.desc;
    send1::<(), *mut ShareBlock>(class, sel("getShareableContentWithCompletionHandler:"), hold.share);
    if !wait_sem(hold.sem) {
        // The callback may still run. The hold stays allocated for it.
        return Err("[overlay] capture: screencapturekit did not answer".into());
    }
    Ok(unsafe { ((*hold.outs).content, (*hold.outs).error) })
}

fn fetch_start(stream: *mut c_void) -> Result<(*mut c_void, bool), String> {
    let hold = Hold::done()?;
    let _descriptor = hold.desc;
    send1::<(), *mut DoneBlock>(stream, sel("startCaptureWithCompletionHandler:"), hold.done);
    if !wait_sem(hold.sem) {
        return Ok((std::ptr::null_mut(), false));
    }
    Ok((unsafe { (*hold.outs).error }, true))
}

fn wait_sem(sem: *mut c_void) -> bool {
    let timeout = unsafe { dispatch_time(0, ANSWER_NS) };
    unsafe { dispatch_semaphore_wait(sem, timeout) == 0 }
}

fn screen_display_id(screen: *mut c_void) -> Option<u32> {
    if screen.is_null() {
        return None;
    }
    let desc = send0::<*mut c_void>(screen, sel("deviceDescription"));
    if desc.is_null() {
        return None;
    }
    let key = ns_string("NSScreenNumber");
    let num = send1::<*mut c_void, *mut c_void>(desc, sel("objectForKey:"), key);
    if num.is_null() {
        return None;
    }
    Some(send0::<u32>(num, sel("unsignedIntValue")))
}

fn find_display(content: *mut c_void, id: u32) -> *mut c_void {
    let displays = send0::<*mut c_void>(content, sel("displays"));
    if displays.is_null() {
        return std::ptr::null_mut();
    }
    let count = send0::<usize>(displays, sel("count"));
    for index in 0..count {
        let display = send1::<*mut c_void, usize>(displays, sel("objectAtIndex:"), index);
        if display.is_null() {
            continue;
        }
        if send0::<u32>(display, sel("displayID")) == id {
            unsafe { objc_retain(display) };
            return display;
        }
    }
    std::ptr::null_mut()
}

fn error_line(prefix: &str, error: *mut c_void) -> String {
    if error.is_null() {
        return format!("{prefix}: screencapturekit failed");
    }
    let text = send0::<*mut c_void>(error, sel("localizedDescription"));
    if text.is_null() {
        return format!("{prefix}: screencapturekit failed");
    }
    let bytes = send0::<*const i8>(text, sel("UTF8String"));
    if bytes.is_null() {
        return format!("{prefix}: screencapturekit failed");
    }
    let msg = unsafe { CStr::from_ptr(bytes) }.to_string_lossy();
    format!("{prefix}: {msg}")
}

fn class_or_err(name: &str) -> Result<*mut c_void, String> {
    let class = cls(name);
    if class.is_null() {
        Err("[overlay] screencapturekit unavailable".into())
    } else {
        Ok(class)
    }
}

fn release(obj: *mut c_void) {
    if !obj.is_null() {
        unsafe { objc_release(obj) };
    }
}

unsafe extern "C" fn on_share(block: *mut ShareBlock, content: *mut c_void, error: *mut c_void) {
    if !content.is_null() {
        objc_retain(content);
    }
    if !error.is_null() {
        objc_retain(error);
    }
    *(*block).out_content = content;
    *(*block).out_error = error;
    dispatch_semaphore_signal((*block).sem);
}

unsafe extern "C" fn on_done(block: *mut DoneBlock, error: *mut c_void) {
    if !error.is_null() {
        objc_retain(error);
    }
    *(*block).out_error = error;
    dispatch_semaphore_signal((*block).sem);
}

unsafe extern "C" fn on_sample(
    _this: *mut c_void,
    _cmd: *mut c_void,
    _stream: *mut c_void,
    sample: *mut c_void,
    kind: isize,
) {
    if kind != 0 || STOP.load(Ordering::Relaxed) || sample.is_null() {
        return;
    }
    if CMSampleBufferIsValid(sample) == 0 {
        return;
    }
    let image = CMSampleBufferGetImageBuffer(sample);
    if image.is_null() {
        return;
    }
    let format = CVPixelBufferGetPixelFormatType(image);
    if format != PIXEL_BGRA8 && format != PIXEL_RGBA8 {
        static ONCE: AtomicBool = AtomicBool::new(false);
        if !ONCE.swap(true, Ordering::Relaxed) {
            eprintln!("[overlay] capture pixel format 0x{format:08X}");
        }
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
    if CVPixelBufferLockBaseAddress(image, LOCK_READ) != 0 {
        return;
    }
    let frame = pixel_frame(image, format);
    CVPixelBufferUnlockBaseAddress(image, LOCK_READ);
    let Some(frame) = frame else { return };
    let width = frame.width;
    let height = frame.height;
    let bytes = frame.rgba.len();
    if slot.publish(frame) {
        println!("{}", reader_slot_line(width, height, bytes));
    }
}

unsafe extern "C" fn on_stop(_this: *mut c_void, _cmd: *mut c_void, _stream: *mut c_void, error: *mut c_void) {
    if STOP.load(Ordering::Relaxed) {
        return;
    }
    let line = error_line("[overlay] capture stopped", error);
    let slot = lock_sink().as_ref().map(|sink| sink.slot.clone());
    if let Some(slot) = slot {
        fail_once(&slot, &line);
    }
}

fn pixel_frame(image: *mut c_void, format: u32) -> Option<crate::actors::ingress::IngressFrame> {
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
    rgba_from_cv(format, src, width as u32, height as u32, stride)
}

fn output_class() -> *mut c_void {
    static CLASS: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let name = CString::new("PresenceCaptureOutput").unwrap();
        let pair = unsafe { objc_allocateClassPair(cls("NSObject"), name.as_ptr(), 0) };
        if pair.is_null() {
            return;
        }
        unsafe {
            class_addMethod(
                pair,
                sel("stream:didOutputSampleBuffer:ofType:"),
                on_sample as *const (),
                c"v@:@@q".as_ptr(),
            );
            class_addMethod(pair, sel("stream:didStopWithError:"), on_stop as *const (), c"v@:@@".as_ptr());
            let output_proto = objc_getProtocol(c"SCStreamOutput".as_ptr());
            let delegate_proto = objc_getProtocol(c"SCStreamDelegate".as_ptr());
            if !output_proto.is_null() {
                class_addProtocol(pair, output_proto);
            }
            if !delegate_proto.is_null() {
                class_addProtocol(pair, delegate_proto);
            }
            objc_registerClassPair(pair);
        }
        CLASS.store(pair, Ordering::SeqCst);
    });
    CLASS.load(Ordering::SeqCst)
}

/// Heap block plus the cells it writes. A copied block still holds these
/// pointers, so the callback and the waiter share one result. On a timeout
/// the allocation stays, because the callback may arrive later.
struct Hold {
    sem: *mut c_void,
    outs: *mut ShareOut,
    desc: *mut BlockDesc,
    share: *mut ShareBlock,
    done: *mut DoneBlock,
}

struct ShareOut {
    content: *mut c_void,
    error: *mut c_void,
}

impl Hold {
    fn share() -> Result<Self, String> {
        let sem = unsafe { dispatch_semaphore_create(0) };
        if sem.is_null() {
            return Err("[overlay] capture: no semaphore".into());
        }
        let outs = Box::into_raw(Box::new(ShareOut {
            content: std::ptr::null_mut(),
            error: std::ptr::null_mut(),
        }));
        let desc = Box::into_raw(Box::new(BlockDesc { reserved: 0, size: std::mem::size_of::<ShareBlock>() }));
        let share = Box::into_raw(Box::new(ShareBlock {
            isa: unsafe { &_NSConcreteStackBlock as *const c_void },
            flags: 0,
            reserved: 0,
            invoke: on_share,
            descriptor: desc,
            sem,
            out_content: unsafe { std::ptr::addr_of_mut!((*outs).content) },
            out_error: unsafe { std::ptr::addr_of_mut!((*outs).error) },
        }));
        Ok(Self { sem, outs, desc, share, done: std::ptr::null_mut() })
    }

    fn done() -> Result<Self, String> {
        let sem = unsafe { dispatch_semaphore_create(0) };
        if sem.is_null() {
            return Err("[overlay] capture: no semaphore".into());
        }
        let outs = Box::into_raw(Box::new(ShareOut {
            content: std::ptr::null_mut(),
            error: std::ptr::null_mut(),
        }));
        let desc = Box::into_raw(Box::new(BlockDesc { reserved: 0, size: std::mem::size_of::<DoneBlock>() }));
        let done = Box::into_raw(Box::new(DoneBlock {
            isa: unsafe { &_NSConcreteStackBlock as *const c_void },
            flags: 0,
            reserved: 0,
            invoke: on_done,
            descriptor: desc,
            sem,
            out_error: unsafe { std::ptr::addr_of_mut!((*outs).error) },
        }));
        Ok(Self { sem, outs, desc, share: std::ptr::null_mut(), done })
    }
}

#[repr(C)]
struct BlockDesc {
    reserved: usize,
    size: usize,
}

#[repr(C)]
struct ShareBlock {
    isa: *const c_void,
    flags: i32,
    reserved: i32,
    invoke: unsafe extern "C" fn(*mut ShareBlock, *mut c_void, *mut c_void),
    descriptor: *const BlockDesc,
    sem: *mut c_void,
    out_content: *mut *mut c_void,
    out_error: *mut *mut c_void,
}

#[repr(C)]
struct DoneBlock {
    isa: *const c_void,
    flags: i32,
    reserved: i32,
    invoke: unsafe extern "C" fn(*mut DoneBlock, *mut c_void),
    descriptor: *const BlockDesc,
    sem: *mut c_void,
    out_error: *mut *mut c_void,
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

fn send3<R, A, B, C>(obj: *mut c_void, cmd: *mut c_void, a: A, b: B, c: C) -> R {
    unsafe {
        let f: unsafe extern "C" fn(*mut c_void, *mut c_void, A, B, C) -> R =
            std::mem::transmute(objc_msgSend as *const ());
        f(obj, cmd, a, b, c)
    }
}

fn send4<R, A, B, C, D>(obj: *mut c_void, cmd: *mut c_void, a: A, b: B, c: C, d: D) -> R {
    unsafe {
        let f: unsafe extern "C" fn(*mut c_void, *mut c_void, A, B, C, D) -> R =
            std::mem::transmute(objc_msgSend as *const ());
        f(obj, cmd, a, b, c, d)
    }
}

#[link(name = "objc", kind = "dylib")]
#[link(name = "Foundation", kind = "framework")]
#[link(name = "AppKit", kind = "framework")]
#[link(name = "CoreGraphics", kind = "framework")]
#[link(name = "CoreVideo", kind = "framework")]
#[link(name = "CoreMedia", kind = "framework")]
#[link(name = "ScreenCaptureKit", kind = "framework")]
#[allow(non_snake_case)]
extern "C" {
    static _NSConcreteStackBlock: c_void;
    fn objc_getClass(name: *const i8) -> *mut c_void;
    fn sel_registerName(name: *const i8) -> *mut c_void;
    fn objc_msgSend();
    fn objc_retain(obj: *mut c_void) -> *mut c_void;
    fn objc_release(obj: *mut c_void);
    fn objc_allocateClassPair(superclass: *mut c_void, name: *const i8, extra: usize) -> *mut c_void;
    fn objc_registerClassPair(cls: *mut c_void);
    fn objc_getProtocol(name: *const i8) -> *mut c_void;
    fn class_addMethod(cls: *mut c_void, name: *mut c_void, imp: *const (), types: *const i8) -> bool;
    fn class_addProtocol(cls: *mut c_void, protocol: *mut c_void) -> bool;
    fn CGRequestScreenCaptureAccess() -> u8;
    fn CMSampleBufferIsValid(sample: *mut c_void) -> u8;
    fn CMSampleBufferGetImageBuffer(sample: *mut c_void) -> *mut c_void;
    fn CVPixelBufferLockBaseAddress(buf: *mut c_void, flags: u64) -> i32;
    fn CVPixelBufferUnlockBaseAddress(buf: *mut c_void, flags: u64) -> i32;
    fn CVPixelBufferGetBaseAddress(buf: *mut c_void) -> *mut c_void;
    fn CVPixelBufferGetBytesPerRow(buf: *mut c_void) -> usize;
    fn CVPixelBufferGetWidth(buf: *mut c_void) -> usize;
    fn CVPixelBufferGetHeight(buf: *mut c_void) -> usize;
    fn CVPixelBufferGetPixelFormatType(buf: *mut c_void) -> u32;
    fn dispatch_semaphore_create(value: isize) -> *mut c_void;
    fn dispatch_semaphore_signal(sem: *mut c_void) -> isize;
    fn dispatch_semaphore_wait(sem: *mut c_void, timeout: u64) -> isize;
    fn dispatch_time(when: u64, delta: i64) -> u64;
    fn dispatch_queue_create(label: *const i8, attr: *const c_void) -> *mut c_void;
}
