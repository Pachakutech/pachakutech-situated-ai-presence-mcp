//! `AVSpeechSynthesizer` plays the utterance. The output object stays for the
//! process. A late finish callback is matched against the utterance pointer,
//! so a replaced clip cannot close the new one.

use std::ffi::{c_void, CString};
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::Once;

static SYNTH: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static UTTERANCE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static PREVIOUS: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static HEARD: AtomicBool = AtomicBool::new(false);
static ENDED: AtomicBool = AtomicBool::new(false);

pub(super) struct SynthObs {
    pub speaking_now: bool,
    pub delegate_heard: bool,
    pub ended: bool,
}

/// Speak `text` in the system voice. Replaces an utterance already running.
pub(super) fn speak(text: &str) -> Result<(), String> {
    let _pool = Pool::new();
    let delegate = install_delegate()?;
    let synth = synthesizer(delegate)?;
    let utterance = make_utterance(text)?;
    let previous = UTTERANCE.swap(utterance, Ordering::SeqCst);
    let older = PREVIOUS.swap(previous, Ordering::SeqCst);
    HEARD.store(false, Ordering::SeqCst);
    ENDED.store(false, Ordering::SeqCst);
    send1::<(), i64>(synth, sel("stopSpeakingAtBoundary:"), 0);
    send1::<(), *mut c_void>(synth, sel("speakUtterance:"), utterance);
    if !older.is_null() {
        unsafe { objc_release(older) }
    }
    Ok(())
}

/// Stop at once. A missing synthesizer is a no-op.
pub(super) fn stop() {
    let synth = SYNTH.load(Ordering::SeqCst);
    if synth.is_null() {
        return;
    }
    if !UTTERANCE.load(Ordering::SeqCst).is_null() {
        ENDED.store(true, Ordering::SeqCst);
    }
    send1::<(), i64>(synth, sel("stopSpeakingAtBoundary:"), 0);
}

pub(super) fn observe_now() -> SynthObs {
    let synth = SYNTH.load(Ordering::SeqCst);
    let speaking_now = !synth.is_null() && send0::<u8>(synth, sel("isSpeaking")) != 0;
    SynthObs {
        speaking_now,
        delegate_heard: HEARD.load(Ordering::SeqCst),
        ended: ENDED.load(Ordering::SeqCst),
    }
}

fn make_utterance(text: &str) -> Result<*mut c_void, String> {
    let ns = ns_utf8(text);
    if ns.is_null() {
        return Err("the system voice could not take the text".into());
    }
    let utterance = send0::<*mut c_void>(cls("AVSpeechUtterance"), sel("alloc"));
    let utterance = send1::<*mut c_void, *mut c_void>(utterance, sel("initWithString:"), ns);
    unsafe { objc_release(ns) }
    if utterance.is_null() {
        return Err("AVSpeechUtterance failed".into());
    }
    Ok(utterance)
}

fn ns_utf8(text: &str) -> *mut c_void {
    let obj = send0::<*mut c_void>(cls("NSString"), sel("alloc"));
    // `NSUTF8StringEncoding`.
    send3(obj, sel("initWithBytes:length:encoding:"), text.as_ptr(), text.len(), 4usize)
}

fn synthesizer(delegate: *mut c_void) -> Result<*mut c_void, String> {
    let existing = SYNTH.load(Ordering::SeqCst);
    if !existing.is_null() {
        return Ok(existing);
    }
    let class = cls("AVSpeechSynthesizer");
    if class.is_null() {
        return Err("AVSpeechSynthesizer is not available".into());
    }
    let obj = send0::<*mut c_void>(class, sel("alloc"));
    let obj = send0::<*mut c_void>(obj, sel("init"));
    if obj.is_null() {
        return Err("AVSpeechSynthesizer is not available".into());
    }
    send1::<(), *mut c_void>(obj, sel("setDelegate:"), delegate);
    SYNTH.store(obj, Ordering::SeqCst);
    Ok(obj)
}

fn install_delegate() -> Result<*mut c_void, String> {
    static ONCE: Once = Once::new();
    static DELEGATE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    ONCE.call_once(|| {
        let name = CString::new("PresenceSpeechDelegate").unwrap();
        let class = unsafe { objc_allocateClassPair(cls("NSObject"), name.as_ptr(), 0) };
        if class.is_null() {
            return;
        }
        let start = unsafe {
            class_addMethod(class, sel("speechSynthesizer:didStartSpeechUtterance:"), did_start as *const (), c"v@:@@".as_ptr())
        };
        let finish = unsafe {
            class_addMethod(class, sel("speechSynthesizer:didFinishSpeechUtterance:"), did_finish as *const (), c"v@:@@".as_ptr())
        };
        let cancel = unsafe {
            class_addMethod(class, sel("speechSynthesizer:didCancelSpeechUtterance:"), did_cancel as *const (), c"v@:@@".as_ptr())
        };
        if !(start && finish && cancel) {
            return;
        }
        unsafe { objc_registerClassPair(class) };
        let obj = send0::<*mut c_void>(class, sel("alloc"));
        let obj = send0::<*mut c_void>(obj, sel("init"));
        DELEGATE.store(obj, Ordering::SeqCst);
    });
    let delegate = DELEGATE.load(Ordering::SeqCst);
    if delegate.is_null() {
        Err("AVSpeechSynthesizer delegate failed".into())
    } else {
        Ok(delegate)
    }
}

fn current(utt: *mut c_void) -> bool {
    !utt.is_null() && utt == UTTERANCE.load(Ordering::SeqCst)
}

unsafe extern "C" fn did_start(_this: *mut c_void, _cmd: *mut c_void, _synth: *mut c_void, utt: *mut c_void) {
    if current(utt) {
        HEARD.store(true, Ordering::SeqCst);
    }
}

unsafe extern "C" fn did_finish(_this: *mut c_void, _cmd: *mut c_void, _synth: *mut c_void, utt: *mut c_void) {
    if current(utt) {
        HEARD.store(false, Ordering::SeqCst);
        ENDED.store(true, Ordering::SeqCst);
    }
}

unsafe extern "C" fn did_cancel(_this: *mut c_void, _cmd: *mut c_void, _synth: *mut c_void, utt: *mut c_void) {
    if current(utt) {
        HEARD.store(false, Ordering::SeqCst);
        ENDED.store(true, Ordering::SeqCst);
    }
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

fn send3<R, A, B, C>(obj: *mut c_void, cmd: *mut c_void, a: A, b: B, c: C) -> R {
    unsafe {
        let f: unsafe extern "C" fn(*mut c_void, *mut c_void, A, B, C) -> R = std::mem::transmute(objc_msgSend as *const ());
        f(obj, cmd, a, b, c)
    }
}

#[link(name = "objc", kind = "dylib")]
#[link(name = "Foundation", kind = "framework")]
#[link(name = "AVFoundation", kind = "framework")]
extern "C" {
    fn objc_getClass(name: *const i8) -> *mut c_void;
    fn sel_registerName(name: *const i8) -> *mut c_void;
    fn objc_msgSend();
    fn objc_release(obj: *mut c_void);
    fn objc_allocateClassPair(superclass: *mut c_void, name: *const i8, extra: usize) -> *mut c_void;
    fn objc_registerClassPair(cls: *mut c_void);
    fn class_addMethod(cls: *mut c_void, name: *mut c_void, imp: *const (), types: *const i8) -> bool;
}
