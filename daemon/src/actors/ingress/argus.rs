//! Argus peer socket. The daemon binds the peer socket only when the camera
//! choice is Argus. This module does not link JetPack libraries and does
//! not read the sensor index. The peer does.
//!
//! One 44-byte little-endian datagram. Kinds 1–3 arrive from the peer.
//! Kinds 4 and 5 are written by this thread only. The present thread still
//! only uses the requeue channel.

use std::collections::VecDeque;
use std::io::{self, ErrorKind};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use super::webcam_dmabuf::{WebcamMsg, WEBCAM_YIELD_ACK};
use super::{
    DRM_FORMAT_ABGR8888, DRM_FORMAT_ARGB8888, DRM_FORMAT_RG88, DRM_FORMAT_XBGR8888, DRM_FORMAT_XRGB8888,
};

pub const ARGUS_DATAGRAM_LEN: usize = 44;
pub const ARGUS_MAGIC: u32 = 0x47524150;
pub const ARGUS_VERSION: u32 = 1;
pub const KIND_STARTED: u32 = 1;
pub const KIND_FRAME: u32 = 2;
pub const KIND_YIELDED: u32 = 3;
pub const KIND_RELEASE: u32 = 4;
pub const KIND_YIELD_ACK: u32 = 5;
pub const ARGUS_FRAME_TTL_NS: u64 = 500_000_000;
pub const ARGUS_STALL_LINE: &str =
    "[webcam] argus frame older than 500ms; avatar keeps sampling the desktop";
pub const ARGUS_RETRY_LINE: &str = "[webcam] argus peer is not connected; retrying";

/// `ts_ns` of 0 is a USB frame and is never stale. A stamp older than 500 ms is.
pub fn frame_is_stale(ts_ns: u64, now_ns: u64) -> bool {
    ts_ns != 0 && now_ns.saturating_sub(ts_ns) > ARGUS_FRAME_TTL_NS
}

/// RG88 needs two bytes per pixel. An 8888 format needs four. Anything else is refused.
pub fn stride_ok(drm_format: u32, width: u32, stride: u32) -> bool {
    let bytes = match drm_format {
        DRM_FORMAT_RG88 => 2u32,
        DRM_FORMAT_XRGB8888 | DRM_FORMAT_ARGB8888 | DRM_FORMAT_XBGR8888 | DRM_FORMAT_ABGR8888 => 4,
        _ => return false,
    };
    stride >= width.saturating_mul(bytes)
}

pub fn fourcc_label(format: u32) -> String {
    format
        .to_le_bytes()
        .iter()
        .map(|byte| {
            if byte.is_ascii_graphic() {
                *byte as char
            } else {
                '?'
            }
        })
        .collect()
}

/// The webcam slot's current index, without the imported images.
/// Expiring a stamp clears `current` and leaves the import count alone.
#[derive(Clone, Debug)]
pub struct FrameCursor {
    pub current: Option<usize>,
    pub count: usize,
    pub retire: Vec<u32>,
    pub ts_ns: u64,
    stall_logged: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameNote {
    Held,
    /// The index was not sampled. The caller requeues it. `log` is the stall line, once.
    Release { log: bool },
}

impl FrameCursor {
    pub fn new(count: usize) -> Self {
        Self {
            current: None,
            count,
            retire: Vec::new(),
            ts_ns: 0,
            stall_logged: false,
        }
    }

    pub fn note(&mut self, index: u32, ts_ns: u64, now_ns: u64) -> FrameNote {
        if self.count == 0 || (index as usize) >= self.count {
            return FrameNote::Release { log: false };
        }
        if frame_is_stale(ts_ns, now_ns) {
            self.retire_other(index);
            self.current = None;
            self.ts_ns = ts_ns;
            let log = !self.stall_logged;
            self.stall_logged = true;
            return FrameNote::Release { log };
        }
        self.retire_other(index);
        self.current = Some(index as usize);
        self.ts_ns = ts_ns;
        self.stall_logged = false;
        FrameNote::Held
    }

    /// Silence. A zero stamp does nothing. Imports are not this cursor's job.
    pub fn expire(&mut self, now_ns: u64) -> bool {
        if self.current.is_none() || !frame_is_stale(self.ts_ns, now_ns) {
            return false;
        }
        self.retire_current();
        if self.stall_logged {
            return false;
        }
        self.stall_logged = true;
        true
    }

    fn retire_other(&mut self, index: u32) {
        if let Some(prev) = self.current.take() {
            if prev != index as usize {
                self.push_retire(prev as u32);
            }
        }
    }

    fn retire_current(&mut self) {
        if let Some(prev) = self.current.take() {
            self.push_retire(prev as u32);
        }
    }

    fn push_retire(&mut self, index: u32) {
        if !self.retire.contains(&index) {
            self.retire.push(index);
        }
    }
}

pub fn resolve_argus_socket(override_path: Option<&str>, presence: &Path) -> PathBuf {
    if let Some(over) = override_path {
        if !over.is_empty() {
            return PathBuf::from(over);
        }
    }
    presence.with_file_name("argus.sock")
}

pub fn socket_path() -> PathBuf {
    let over = std::env::var("PRESENCE_ARGUS_SOCKET").ok();
    resolve_argus_socket(over.as_deref(), &crate::socket_path())
}

pub fn encode(
    kind: u32,
    width: u32,
    height: u32,
    stride: u32,
    drm_format: u32,
    index: u32,
    seq: u32,
    ts_ns: u64,
) -> [u8; ARGUS_DATAGRAM_LEN] {
    let mut out = [0u8; ARGUS_DATAGRAM_LEN];
    out[0..4].copy_from_slice(&ARGUS_MAGIC.to_le_bytes());
    out[4..8].copy_from_slice(&ARGUS_VERSION.to_le_bytes());
    out[8..12].copy_from_slice(&kind.to_le_bytes());
    out[12..16].copy_from_slice(&width.to_le_bytes());
    out[16..20].copy_from_slice(&height.to_le_bytes());
    out[20..24].copy_from_slice(&stride.to_le_bytes());
    out[24..28].copy_from_slice(&drm_format.to_le_bytes());
    out[28..32].copy_from_slice(&index.to_le_bytes());
    out[32..36].copy_from_slice(&seq.to_le_bytes());
    out[36..44].copy_from_slice(&ts_ns.to_le_bytes());
    out
}

/// Kind 1 needs three fds. A bad magic drops the datagram and the fds.
pub fn decode_message(bytes: &[u8], fds: Vec<OwnedFd>) -> Option<WebcamMsg> {
    if bytes.len() != ARGUS_DATAGRAM_LEN {
        return None;
    }
    let magic = u32::from_le_bytes(bytes[0..4].try_into().ok()?);
    if magic != ARGUS_MAGIC {
        return None;
    }
    let version = u32::from_le_bytes(bytes[4..8].try_into().ok()?);
    if version != ARGUS_VERSION {
        return None;
    }
    let kind = u32::from_le_bytes(bytes[8..12].try_into().ok()?);
    let width = u32::from_le_bytes(bytes[12..16].try_into().ok()?);
    let height = u32::from_le_bytes(bytes[16..20].try_into().ok()?);
    let stride = u32::from_le_bytes(bytes[20..24].try_into().ok()?);
    let drm_format = u32::from_le_bytes(bytes[24..28].try_into().ok()?);
    let index = u32::from_le_bytes(bytes[28..32].try_into().ok()?);
    let seq = u32::from_le_bytes(bytes[32..36].try_into().ok()?);
    let ts_ns = u64::from_le_bytes(bytes[36..44].try_into().ok()?);
    match kind {
        KIND_STARTED => {
            if fds.len() != 3 {
                return None;
            }
            Some(WebcamMsg::Started {
                width,
                height,
                stride,
                drm_format,
                fds,
            })
        }
        KIND_FRAME => Some(WebcamMsg::Frame { index, seq, ts_ns }),
        KIND_YIELDED => Some(WebcamMsg::Yielded),
        _ => None,
    }
}

pub fn spawn(
    enabled: Arc<AtomicBool>,
    wake: Arc<(Mutex<()>, Condvar)>,
    requeue: Receiver<u32>,
) -> Receiver<WebcamMsg> {
    let (tx, rx) = mpsc::sync_channel(1);
    let path = socket_path();
    let listener = match bind_argus_socket(&path) {
        Ok(fd) => fd,
        Err(err) => {
            eprintln!("[webcam] argus bind failed: {err}");
            return rx;
        }
    };
    println!("[webcam] argus listening {}", path.display());
    if thread::Builder::new()
        .name("presence-argus".into())
        .spawn(move || serve(listener, enabled, wake, requeue, tx))
        .is_err()
    {
        eprintln!("[webcam] argus thread did not start");
    }
    rx
}

fn bind_argus_socket(path: &Path) -> io::Result<OwnedFd> {
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let raw = unsafe {
        libc::socket(
            libc::AF_UNIX,
            libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
            0,
        )
    };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };
    let mut addr: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    let len = sun_len(&mut addr, path)?;
    if unsafe { libc::bind(fd.as_raw_fd(), &addr as *const _ as *const libc::sockaddr, len) } < 0 {
        return Err(io::Error::last_os_error());
    }
    if unsafe { libc::listen(fd.as_raw_fd(), 4) } < 0 {
        let err = io::Error::last_os_error();
        let _ = std::fs::remove_file(path);
        return Err(err);
    }
    if let Err(err) = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)) {
        let _ = std::fs::remove_file(path);
        return Err(err);
    }
    Ok(fd)
}

fn sun_len(addr: &mut libc::sockaddr_un, path: &Path) -> io::Result<libc::socklen_t> {
    let bytes = path.as_os_str().as_bytes();
    if bytes.len() + 1 > addr.sun_path.len() {
        return Err(io::Error::new(ErrorKind::InvalidInput, "argus socket path is too long"));
    }
    addr.sun_family = libc::AF_UNIX as libc::sa_family_t;
    for (i, byte) in bytes.iter().enumerate() {
        addr.sun_path[i] = *byte as libc::c_char;
    }
    Ok((std::mem::size_of::<libc::sa_family_t>() + bytes.len() + 1) as libc::socklen_t)
}

fn would_block(err: &io::Error) -> bool {
    err.kind() == ErrorKind::WouldBlock
        || err.raw_os_error() == Some(libc::EAGAIN)
        || err.raw_os_error() == Some(libc::EWOULDBLOCK)
}

fn send_bytes(fd: i32, bytes: &[u8]) -> io::Result<()> {
    let n = unsafe {
        libc::send(
            fd,
            bytes.as_ptr().cast(),
            bytes.len(),
            libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL,
        )
    };
    if n < 0 {
        return Err(io::Error::last_os_error());
    }
    if n as usize != bytes.len() {
        return Err(io::Error::new(ErrorKind::WriteZero, "short argus datagram"));
    }
    Ok(())
}

#[repr(align(8))]
struct Control([u8; 256]);

fn recv_message(fd: i32) -> io::Result<Option<WebcamMsg>> {
    let mut bytes = [0u8; ARGUS_DATAGRAM_LEN];
    let mut iov = libc::iovec {
        iov_base: bytes.as_mut_ptr().cast(),
        iov_len: bytes.len(),
    };
    let mut control = Control([0u8; 256]);
    let mut hdr: libc::msghdr = unsafe { std::mem::zeroed() };
    hdr.msg_iov = &mut iov;
    hdr.msg_iovlen = 1;
    hdr.msg_control = control.0.as_mut_ptr().cast();
    hdr.msg_controllen = control.0.len();
    let n = unsafe { libc::recvmsg(fd, &mut hdr, libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL) };
    if n < 0 {
        let err = io::Error::last_os_error();
        if would_block(&err) {
            return Ok(None);
        }
        return Err(err);
    }
    let fds = take_rights(&hdr);
    if n == 0 {
        return Err(io::Error::new(ErrorKind::UnexpectedEof, "argus peer closed"));
    }
    if n as usize != ARGUS_DATAGRAM_LEN || (hdr.msg_flags & libc::MSG_CTRUNC) != 0 {
        return Ok(None);
    }
    Ok(decode_message(&bytes, fds))
}

fn take_rights(hdr: &libc::msghdr) -> Vec<OwnedFd> {
    let mut out = Vec::new();
    unsafe {
        let mut cmsg = libc::CMSG_FIRSTHDR(hdr);
        while !cmsg.is_null() {
            if (*cmsg).cmsg_level == libc::SOL_SOCKET && (*cmsg).cmsg_type == libc::SCM_RIGHTS {
                let data = libc::CMSG_DATA(cmsg);
                let header = libc::CMSG_LEN(0) as usize;
                let len = (*cmsg).cmsg_len as usize;
                if len >= header {
                    let count = (len - header) / std::mem::size_of::<libc::c_int>();
                    let ptr = data as *const libc::c_int;
                    for i in 0..count {
                        let raw = *ptr.add(i);
                        if raw >= 0 {
                            out.push(OwnedFd::from_raw_fd(raw));
                        }
                    }
                }
            }
            cmsg = libc::CMSG_NXTHDR(hdr, cmsg);
        }
    }
    out
}

fn send_with_fds(fd: i32, bytes: &[u8], fds: &[i32]) -> io::Result<()> {
    let mut iov = libc::iovec {
        iov_base: bytes.as_ptr() as *mut libc::c_void,
        iov_len: bytes.len(),
    };
    let mut control = Control([0u8; 256]);
    let mut hdr: libc::msghdr = unsafe { std::mem::zeroed() };
    hdr.msg_iov = &mut iov;
    hdr.msg_iovlen = 1;
    if !fds.is_empty() {
        let space = unsafe { libc::CMSG_SPACE((fds.len() * std::mem::size_of::<libc::c_int>()) as _) };
        if space as usize > control.0.len() {
            return Err(io::Error::new(ErrorKind::InvalidInput, "too many argus fds"));
        }
        hdr.msg_control = control.0.as_mut_ptr().cast();
        hdr.msg_controllen = space as _;
        unsafe {
            let cmsg = libc::CMSG_FIRSTHDR(&hdr);
            if cmsg.is_null() {
                return Err(io::Error::new(ErrorKind::InvalidInput, "argus control header"));
            }
            (*cmsg).cmsg_level = libc::SOL_SOCKET;
            (*cmsg).cmsg_type = libc::SCM_RIGHTS;
            (*cmsg).cmsg_len = libc::CMSG_LEN((fds.len() * std::mem::size_of::<libc::c_int>()) as _) as _;
            std::ptr::copy_nonoverlapping(
                fds.as_ptr().cast::<u8>(),
                libc::CMSG_DATA(cmsg),
                fds.len() * std::mem::size_of::<libc::c_int>(),
            );
        }
    }
    let n = unsafe { libc::sendmsg(fd, &hdr, libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL) };
    if n < 0 {
        return Err(io::Error::last_os_error());
    }
    if n as usize != bytes.len() {
        return Err(io::Error::new(ErrorKind::WriteZero, "short argus datagram"));
    }
    Ok(())
}

fn encode_down(index: u32) -> [u8; ARGUS_DATAGRAM_LEN] {
    if index == WEBCAM_YIELD_ACK {
        encode(KIND_YIELD_ACK, 0, 0, 0, 0, WEBCAM_YIELD_ACK, 0, 0)
    } else {
        encode(KIND_RELEASE, 0, 0, 0, 0, index, 0, 0)
    }
}

fn enqueue(out: &mut VecDeque<u32>, index: u32) {
    if !out.contains(&index) {
        out.push_back(index);
    }
}

/// `false` when the peer is dead. An `EAGAIN` leaves the index at the front.
fn flush_outbox(fd: i32, out: &mut VecDeque<u32>) -> bool {
    while let Some(&index) = out.front() {
        match send_bytes(fd, &encode_down(index)) {
            Ok(()) => {
                out.pop_front();
            }
            Err(err) if would_block(&err) => return true,
            Err(_) => return false,
        }
    }
    true
}

fn forward(
    tx: &SyncSender<WebcamMsg>,
    out: &mut VecDeque<u32>,
    saw_start: &mut bool,
    msg: WebcamMsg,
) -> bool {
    match msg {
        WebcamMsg::Started { .. } => {
            *saw_start = true;
            tx.send(msg).is_ok()
        }
        WebcamMsg::Frame { .. } => match tx.try_send(msg) {
            Ok(()) => true,
            Err(TrySendError::Full(WebcamMsg::Frame { index, .. })) => {
                enqueue(out, index);
                true
            }
            Err(TrySendError::Full(_)) => true,
            Err(TrySendError::Disconnected(_)) => false,
        },
        WebcamMsg::Yielded => {
            *saw_start = false;
            tx.send(msg).is_ok()
        }
    }
}

fn wait_yield_ack(requeue: &Receiver<u32>) -> bool {
    loop {
        match requeue.recv_timeout(Duration::from_millis(200)) {
            Ok(index) if index == WEBCAM_YIELD_ACK => return true,
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return false,
        }
    }
}

fn abandon(
    peer: &mut Option<OwnedFd>,
    out: &mut VecDeque<u32>,
    saw_start: &mut bool,
    tx: &SyncSender<WebcamMsg>,
    requeue: &Receiver<u32>,
) -> bool {
    *peer = None;
    out.clear();
    if !*saw_start {
        return true;
    }
    *saw_start = false;
    if tx.send(WebcamMsg::Yielded).is_err() {
        return false;
    }
    wait_yield_ack(requeue)
}

fn accept_one(listener: i32) -> Option<i32> {
    let fd = unsafe {
        libc::accept4(
            listener,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
        )
    };
    if fd < 0 {
        None
    } else {
        Some(fd)
    }
}

fn park(wake: &Arc<(Mutex<()>, Condvar)>, dur: Duration) {
    let (lock, cvar) = &**wake;
    let guard = lock.lock().unwrap();
    let _ = cvar.wait_timeout(guard, dur);
}

fn serve(
    listener: OwnedFd,
    enabled: Arc<AtomicBool>,
    wake: Arc<(Mutex<()>, Condvar)>,
    requeue: Receiver<u32>,
    tx: SyncSender<WebcamMsg>,
) {
    let mut peer: Option<OwnedFd> = None;
    let mut outbox: VecDeque<u32> = VecDeque::new();
    let mut logged_retry = false;
    let mut saw_start = false;
    loop {
        if !enabled.load(Ordering::Relaxed) && peer.is_none() {
            park(&wake, Duration::from_secs(1));
            continue;
        }
        while let Ok(index) = requeue.try_recv() {
            enqueue(&mut outbox, index);
        }
        let peer_fd = peer.as_ref().map(|fd| fd.as_raw_fd());
        if let Some(fd) = peer_fd {
            if !flush_outbox(fd, &mut outbox) {
                if !abandon(&mut peer, &mut outbox, &mut saw_start, &tx, &requeue) {
                    return;
                }
                logged_retry = false;
            }
        }
        let peer_fd = peer.as_ref().map(|fd| fd.as_raw_fd());
        if let Some(fd) = peer_fd {
            match recv_message(fd) {
                Ok(Some(msg)) => {
                    if !forward(&tx, &mut outbox, &mut saw_start, msg) {
                        return;
                    }
                }
                Ok(None) => {}
                Err(_) => {
                    if !abandon(&mut peer, &mut outbox, &mut saw_start, &tx, &requeue) {
                        return;
                    }
                    logged_retry = false;
                }
            }
        }
        let peer_fd = peer.as_ref().map(|fd| fd.as_raw_fd());
        if let Some(fd) = peer_fd {
            if !flush_outbox(fd, &mut outbox) {
                if !abandon(&mut peer, &mut outbox, &mut saw_start, &tx, &requeue) {
                    return;
                }
                logged_retry = false;
            }
        }
        let peer_fd = peer.as_ref().map(|fd| fd.as_raw_fd()).unwrap_or(-1);
        let mut polls = [
            libc::pollfd {
                fd: listener.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: peer_fd,
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        let nfd = if peer_fd >= 0 { 2 } else { 1 };
        let timeout = if peer_fd >= 0 { 20 } else { 1000 };
        let _ = unsafe { libc::poll(polls.as_mut_ptr(), nfd, timeout) };
        if nfd == 2
            && polls[1].revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0
            && polls[1].revents & libc::POLLIN == 0
        {
            if !abandon(&mut peer, &mut outbox, &mut saw_start, &tx, &requeue) {
                return;
            }
            logged_retry = false;
        }
        if polls[0].revents & libc::POLLIN != 0 {
            while let Some(raw) = accept_one(listener.as_raw_fd()) {
                let new_fd = unsafe { OwnedFd::from_raw_fd(raw) };
                if peer.is_some() && !abandon(&mut peer, &mut outbox, &mut saw_start, &tx, &requeue) {
                    return;
                }
                peer = Some(new_fd);
                logged_retry = false;
            }
        }
        if peer.is_none() && enabled.load(Ordering::Relaxed) && !logged_retry {
            eprintln!("{ARGUS_RETRY_LINE}");
            logged_retry = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seqpair() -> (OwnedFd, OwnedFd) {
        let mut sv = [0i32; 2];
        let rc = unsafe {
            libc::socketpair(
                libc::AF_UNIX,
                libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC,
                0,
                sv.as_mut_ptr(),
            )
        };
        assert_eq!(rc, 0);
        unsafe { (OwnedFd::from_raw_fd(sv[0]), OwnedFd::from_raw_fd(sv[1])) }
    }

    fn pipes(n: usize) -> Vec<(OwnedFd, OwnedFd)> {
        (0..n)
            .map(|_| {
                let mut ends = [0i32; 2];
                assert_eq!(unsafe { libc::pipe(ends.as_mut_ptr()) }, 0);
                unsafe { (OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1])) }
            })
            .collect()
    }

    #[test]
    fn gj2_1_fixture_datagram() {
        assert_eq!(ARGUS_DATAGRAM_LEN, 44);
        assert_eq!(ARGUS_MAGIC, 0x47524150);
        let (daemon, peer) = seqpair();
        let ends = pipes(3);
        let raw: Vec<i32> = ends.iter().map(|(_, write)| write.as_raw_fd()).collect();
        let started = encode(KIND_STARTED, 640, 480, 2560, DRM_FORMAT_ABGR8888, 0, 0, 0);
        assert_eq!(started.len(), 44);
        send_with_fds(peer.as_raw_fd(), &started, &raw).unwrap();
        match recv_message(daemon.as_raw_fd()).unwrap().unwrap() {
            WebcamMsg::Started {
                width,
                height,
                stride,
                drm_format,
                fds,
            } => {
                assert_eq!((width, height, stride), (640, 480, 2560));
                assert_eq!(drm_format, DRM_FORMAT_ABGR8888);
                assert_eq!(fds.len(), 3);
                for fd in &fds {
                    assert!(unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFD) } >= 0);
                }
            }
            WebcamMsg::Frame { .. } => panic!("kind 1 became a frame"),
            WebcamMsg::Yielded => panic!("kind 1 became yielded"),
        }
        let ts = 1_000_000_000u64;
        let frame = encode(KIND_FRAME, 0, 0, 0, 0, 2, 7, ts);
        send_bytes(peer.as_raw_fd(), &frame).unwrap();
        match recv_message(daemon.as_raw_fd()).unwrap().unwrap() {
            WebcamMsg::Frame { index, seq, ts_ns } => {
                assert_eq!(index, 2);
                assert_eq!(seq, 7);
                assert_eq!(ts_ns, ts);
            }
            WebcamMsg::Started { .. } => panic!("kind 2 became started"),
            WebcamMsg::Yielded => panic!("kind 2 became yielded"),
        }
        send_bytes(peer.as_raw_fd(), &encode(KIND_YIELDED, 0, 0, 0, 0, 0, 0, 0)).unwrap();
        assert!(matches!(recv_message(daemon.as_raw_fd()).unwrap().unwrap(), WebcamMsg::Yielded));
        let mut bad = encode(KIND_FRAME, 0, 0, 0, 0, 1, 1, 1);
        bad[0] = 0;
        assert!(decode_message(&bad, Vec::new()).is_none());
    }

    #[test]
    fn gj2_2_stride_ok() {
        assert!(stride_ok(DRM_FORMAT_RG88, 640, 1280));
        assert!(stride_ok(DRM_FORMAT_RG88, 640, 1281));
        assert!(!stride_ok(DRM_FORMAT_RG88, 640, 1279));
        assert!(stride_ok(DRM_FORMAT_ABGR8888, 640, 2560));
        assert!(!stride_ok(DRM_FORMAT_ABGR8888, 640, 2559));
        assert!(stride_ok(DRM_FORMAT_ARGB8888, 10, 40));
        assert!(!stride_ok(0, 10, 4000));
    }

    #[test]
    fn gj2_5_stale_frame_clears_the_current_index() {
        let imports = 3;
        let mut cursor = FrameCursor::new(imports);
        let t0 = 10_000_000_000u64;
        assert_eq!(cursor.note(0, t0, t0), FrameNote::Held);
        assert_eq!(cursor.current, Some(0));
        assert!(!cursor.expire(t0 + ARGUS_FRAME_TTL_NS));
        assert_eq!(cursor.current, Some(0));
        assert!(cursor.expire(t0 + ARGUS_FRAME_TTL_NS + 1));
        assert_eq!(cursor.current, None);
        assert_eq!(cursor.retire, vec![0]);
        assert_eq!(imports, 3);
        assert!(!cursor.expire(t0 + ARGUS_FRAME_TTL_NS + 2));
        let fresh = t0 + 2 * ARGUS_FRAME_TTL_NS;
        assert_eq!(cursor.note(1, fresh, fresh), FrameNote::Held);
        assert_eq!(cursor.current, Some(1));
        assert_eq!(imports, 3);

        let mut again = FrameCursor::new(3);
        assert_eq!(again.note(0, t0, t0), FrameNote::Held);
        assert_eq!(
            again.note(1, t0, t0 + ARGUS_FRAME_TTL_NS + 1),
            FrameNote::Release { log: true }
        );
        assert_eq!(again.current, None);
        assert!(again.retire.contains(&0));
        assert_eq!(again.note(2, fresh, fresh), FrameNote::Held);
        assert_eq!(again.current, Some(2));

        let mut usb = FrameCursor::new(3);
        assert_eq!(usb.note(0, 0, u64::MAX), FrameNote::Held);
        assert!(!usb.expire(u64::MAX));
        assert_eq!(usb.current, Some(0));
        assert!(usb.retire.is_empty());

        let overlay = include_str!("../../overlay.rs");
        let start = overlay.find("fn expire_webcam_frame").expect("expire");
        let body = &overlay[start..];
        let end = body.find("\n    pub fn ").expect("next method");
        let expire = &body[..end];
        assert!(!expire.contains("images"));
        assert!(expire.contains("cursor.expire"));
    }

    #[test]
    fn gj2_6_pool_drops_when_full_and_does_not_block() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../jetson/presence-argus");
        for name in ["pool.c", "pool.h", "wire.c", "wire.h", "socket.c", "socket.h", "pool_test.c"] {
            let text = std::fs::read_to_string(dir.join(name)).unwrap();
            assert!(!text.contains("nvbuf"), "{name}");
            assert!(!text.contains("Argus/"), "{name}");
            assert!(!text.contains("sync_file"), "{name}");
        }
        let peer = std::fs::read_to_string(dir.join("peer.cpp")).unwrap();
        assert!(peer.contains("PRESENCE_ARGUS_SENSOR"));
        assert!(peer.contains("NvBufSurfTransform"));
        assert!(peer.contains("NvBufSurfaceSyncForDevice"));
        assert!(!peer.contains("sync_file"));
        let probe = std::fs::read_to_string(dir.join("nvmap_probe.cpp")).unwrap();
        assert!(!probe.contains("argus.sock"));
        assert!(!probe.contains("Argus/Argus.h"));
        assert!(probe.contains("NvBufSurfaceCreate"));
        let bin = std::env::temp_dir().join(format!(
            "presence-argus-pool-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _rm = Remove(&bin);
        let compile = std::process::Command::new("cc")
            .args([
                "-std=c11",
                "-Wall",
                "-Werror",
                "-D_GNU_SOURCE",
                "-I",
                dir.to_str().unwrap(),
                "-o",
                bin.to_str().unwrap(),
                "pool.c",
                "wire.c",
                "socket.c",
                "pool_test.c",
            ])
            .current_dir(&dir)
            .output()
            .expect("cc");
        assert!(
            compile.status.success(),
            "cc\n{}{}",
            String::from_utf8_lossy(&compile.stdout),
            String::from_utf8_lossy(&compile.stderr)
        );
        let run = std::process::Command::new(&bin).output().expect("pool test");
        assert!(
            run.status.success(),
            "pool test status {:?}\n{}{}",
            run.status.code(),
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
    }

    #[test]
    fn argus_socket_is_mode_0600_seqpacket() {
        let path = std::env::temp_dir().join(format!(
            "presence-argus-{}-{}.sock",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _rm = Remove(&path);
        let fd = bind_argus_socket(&path).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let mut ty: libc::c_int = 0;
        let mut len = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
        let rc = unsafe {
            libc::getsockopt(
                fd.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_TYPE,
                &mut ty as *mut libc::c_int as *mut libc::c_void,
                &mut len,
            )
        };
        assert_eq!(rc, 0);
        assert_eq!(ty, libc::SOCK_SEQPACKET);
        drop(fd);
    }

    #[test]
    fn argus_path_is_the_sibling_unless_overridden() {
        let presence = Path::new("/run/user/1000/pachakutech/presence.sock");
        assert_eq!(
            resolve_argus_socket(None, presence),
            PathBuf::from("/run/user/1000/pachakutech/argus.sock")
        );
        assert_eq!(
            resolve_argus_socket(Some(""), presence),
            PathBuf::from("/run/user/1000/pachakutech/argus.sock")
        );
        assert_eq!(
            resolve_argus_socket(Some("/tmp/custom.sock"), presence),
            PathBuf::from("/tmp/custom.sock")
        );
    }

    #[test]
    fn daemon_does_not_read_the_sensor_or_link_jetpack() {
        let src = include_str!("argus.rs");
        let prod = src.split("mod tests").next().unwrap();
        assert!(!prod.contains("PRESENCE_ARGUS_SENSOR"));
        assert!(!prod.contains("sync_file"));
        assert!(!prod.contains("libnvinfer"));
        assert!(!prod.contains("libcudart"));
        assert!(!prod.contains("adopt_webcam"));
        assert!(!prod.contains("import_dmabuf"));
        let overlay = include_str!("../../overlay.rs");
        assert!(!overlay.contains("PRESENCE_ARGUS_SENSOR"));
        assert!(!overlay.contains("sync_file"));
        assert!(!overlay.contains("#[cfg"));
        assert!(!overlay.contains("KIND_RELEASE"));
        assert!(!overlay.contains("sendmsg"));
        assert!(!overlay.contains("argus.sock"));
        let v4l2 = include_str!("webcam_dmabuf.rs");
        assert!(!v4l2.contains("PRESENCE_ARGUS_SENSOR"));
        let start = overlay.find("camera_choice(").expect("camera arm");
        let end = overlay[start..].find("attach_splats").expect("arm ends before splats");
        let arm = &overlay[start..start + end];
        assert!(arm.contains("CameraChoice::V4l2"));
        assert!(arm.contains("CameraChoice::Argus"));
        assert!(!arm.contains("argus_not_built_line"));
        assert_eq!(arm.matches("webcam_dmabuf::spawn").count(), 1);
        assert_eq!(arm.matches("argus::spawn").count(), 1);
        assert_eq!(arm.matches("device_path").count(), 1);
        assert!(!arm.contains("/dev/video0"));
        assert!(!arm.contains("webcam_v4l2"));
        let cargo = include_str!("../../../Cargo.toml");
        assert!(!cargo.contains("libargus"));
        assert!(!cargo.contains("nvbuf"));
        let pkg = include_str!("../../../../package.json");
        let line = pkg.lines().find(|line| line.contains("\"build:daemon\"")).unwrap();
        assert!(!line.contains("presence-argus"));
        assert!(!line.contains("--target"));
        assert_eq!(ARGUS_RETRY_LINE, "[webcam] argus peer is not connected; retrying");
        assert_eq!(
            ARGUS_STALL_LINE,
            "[webcam] argus frame older than 500ms; avatar keeps sampling the desktop"
        );
    }

    #[test]
    fn kind_4_stays_queued_on_eagain() {
        let (daemon, peer) = seqpair();
        // Fill the socket so the next send returns EAGAIN. A seqpacket buffer
        // holds a modest number of 44-byte datagrams.
        let bytes = encode(KIND_RELEASE, 0, 0, 0, 0, 1, 0, 0);
        let mut sent = 0;
        loop {
            match send_bytes(peer.as_raw_fd(), &bytes) {
                Ok(()) => sent += 1,
                Err(err) if would_block(&err) => break,
                Err(err) => panic!("{err}"),
            }
            assert!(sent < 100_000, "socket never filled");
        }
        let mut out = VecDeque::from([3u32]);
        assert!(flush_outbox(peer.as_raw_fd(), &mut out));
        assert_eq!(out.front().copied(), Some(3));
        // The filler datagrams are ahead of the queued index. Drain them,
        // then the retry is the next datagram.
        loop {
            match recv_raw(daemon.as_raw_fd()).unwrap() {
                Some(_) => {}
                None => break,
            }
        }
        assert!(flush_outbox(peer.as_raw_fd(), &mut out));
        assert!(out.is_empty());
        let got = recv_raw(daemon.as_raw_fd()).unwrap().expect("kind 4");
        assert!(decode_message(&got, Vec::new()).is_none());
        let kind = u32::from_le_bytes(got[8..12].try_into().unwrap());
        let index = u32::from_le_bytes(got[28..32].try_into().unwrap());
        assert_eq!(kind, KIND_RELEASE);
        assert_eq!(index, 3);
    }

    fn recv_raw(fd: i32) -> io::Result<Option<[u8; ARGUS_DATAGRAM_LEN]>> {
        let mut bytes = [0u8; ARGUS_DATAGRAM_LEN];
        let n = unsafe {
            libc::recv(fd, bytes.as_mut_ptr().cast(), bytes.len(), libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL)
        };
        if n < 0 {
            let err = io::Error::last_os_error();
            if would_block(&err) {
                return Ok(None);
            }
            return Err(err);
        }
        if n as usize != ARGUS_DATAGRAM_LEN {
            return Err(io::Error::new(ErrorKind::UnexpectedEof, "short argus datagram"));
        }
        Ok(Some(bytes))
    }

    struct Remove<'a>(&'a Path);
    impl Drop for Remove<'_> {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(self.0);
        }
    }
}
