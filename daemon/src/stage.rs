//! Situated snapshot. `PSTG` is one heat observation. `PSTF` is one mouth clip.
//!
//! The bytes of each line are the datagram: one JSON object, no length prefix,
//! and no trailing newline. `sampledNs` and `playheadOriginNs` are
//! `CLOCK_MONOTONIC` nanoseconds on this host. The encoder does not read the
//! clock and does not read `PRESENCE_STAGE`. The publisher does.

use crate::speech::faceanim::{shape_target, Cue};
#[cfg(target_os = "linux")]
use std::io::{self, ErrorKind};
use std::os::fd::RawFd;
#[cfg(target_os = "linux")]
use std::os::unix::ffi::OsStrExt;
#[cfg(target_os = "linux")]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// Screen-text `MAX_AGE`, in milliseconds. A peer drops an older snapshot.
const TTL_MS: u64 = 8000;
/// Same caps as the heat shader. A wider grid is not a snapshot.
const MAX_COLS: u32 = 192;
const MAX_ROWS: u32 = 108;
/// The heat mask holds three rects.
const MAX_MARKS: usize = 3;
const MAX_CUES: usize = 512;
/// `FaceAnim::sample` fades a cue open over this many seconds.
const FADE_S: f64 = 0.06;
/// The overlay stores at most one visible grid per this many nanoseconds.
const GATE_NS: u64 = 100_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageChoice {
    Off,
    On,
}

/// `None`, `""`, and `"0"` are off. `"1"` and `"json"` are on.
/// Any other string is off. The value is the variable's text, not the process environment.
pub fn stage_choice(value: Option<&str>) -> StageChoice {
    match value {
        Some("1") | Some("json") => StageChoice::On,
        _ => StageChoice::Off,
    }
}

#[derive(Clone, Debug)]
pub struct StageHeat {
    pub cols: u32,
    pub rows: u32,
    pub cell_px: u32,
    pub values: Vec<f32>,
}

#[derive(Clone, Debug)]
pub struct StageMark {
    pub id: String,
    pub u: f32,
    pub v: f32,
    pub w: f32,
    pub h: f32,
    pub x: i32,
    pub y: i32,
    pub pixel_w: i32,
    pub pixel_h: i32,
}

#[derive(Clone, Debug)]
pub struct StageSeat {
    pub x: i32,
    pub y: i32,
    pub edge: i32,
}

#[derive(Clone, Debug)]
pub struct StageAim {
    pub id: String,
    pub u: f32,
    pub v: f32,
    pub w: f32,
    pub h: f32,
}

/// One observation. `seq` counts successful `PSTG` writes. `frame` counts grids the overlay stored.
#[derive(Clone, Debug)]
pub struct StageSnapshot {
    pub seq: u64,
    pub frame: u64,
    pub sampled_ns: u64,
    pub hidden: bool,
    pub screen_w: u32,
    pub screen_h: u32,
    pub heat: StageHeat,
    pub marks: Vec<StageMark>,
    pub seat: StageSeat,
    pub aim: Option<StageAim>,
    pub talking: bool,
    pub gesture_theta: f32,
    pub gesture_yaw: f32,
    pub presence_id: Option<String>,
}

/// One clip. `seq` counts `PSTF` writes. `clip` counts `start_playback`.
#[derive(Clone, Debug)]
pub struct FaceClip {
    pub seq: u64,
    pub clip: u64,
    pub ended: bool,
    pub playhead_origin_ns: u64,
    pub latency_ns: u64,
    pub duration_s: f32,
    pub cues: Vec<Cue>,
}

/// Encode one `PSTG` object. A hidden snapshot keeps the screen size and drops
/// the cells, the marks, and the aim.
pub fn stage_line(snap: &StageSnapshot) -> Result<String, String> {
    if snap.screen_w < 1 || snap.screen_h < 1 {
        return Err("screen".into());
    }
    let gesture_theta = finite(snap.gesture_theta, "gesture")?;
    let gesture_yaw = finite(snap.gesture_yaw, "gesture")?;
    let (values, marks, aim) = if snap.hidden {
        ("[]".to_string(), "[]".to_string(), "null".to_string())
    } else {
        check_grid(&snap.heat)?;
        (
            heat_values(&snap.heat.values)?,
            kept_marks(&snap.marks)?,
            aim_json(snap.aim.as_ref())?,
        )
    };

    let mut heat = Obj::new();
    heat.field("cols", &json_u64(snap.heat.cols as u64));
    heat.field("rows", &json_u64(snap.heat.rows as u64));
    heat.field("cellPx", &json_u64(snap.heat.cell_px as u64));
    heat.field("values", &values);

    let mut seat = Obj::new();
    seat.field("x", &json_i64(snap.seat.x as i64));
    seat.field("y", &json_i64(snap.seat.y as i64));
    seat.field("edge", &json_i64(snap.seat.edge as i64));
    seat.field("u", &ratio(snap.seat.x, snap.seat.edge, snap.screen_w)?);
    seat.field("v", &ratio(snap.seat.y, snap.seat.edge, snap.screen_h)?);

    let presence = match &snap.presence_id {
        Some(id) => json_str(id),
        None => "null".to_string(),
    };

    let mut line = Obj::new();
    line.field("magic", "\"PSTG\"");
    line.field("version", "1");
    line.field("seq", &json_u64(snap.seq));
    line.field("frame", &json_u64(snap.frame));
    line.field("sampledNs", &json_u64(snap.sampled_ns));
    line.field("ttlMs", &json_u64(TTL_MS));
    line.field("hidden", if snap.hidden { "true" } else { "false" });
    line.field("screenW", &json_u64(snap.screen_w as u64));
    line.field("screenH", &json_u64(snap.screen_h as u64));
    line.field("heat", &heat.finish());
    line.field("marks", &marks);
    line.field("seat", &seat.finish());
    line.field("aim", &aim);
    line.field("talking", if snap.talking { "true" } else { "false" });
    line.field("gestureTheta", &gesture_theta);
    line.field("gestureYaw", &gesture_yaw);
    line.field("presenceId", &presence);
    Ok(line.finish())
}

/// Encode one `PSTF` object. Jaw is `shape_target` of the cue's first letter.
/// An ended clip has no cues and a duration of 0.
pub fn face_line(clip: &FaceClip) -> Result<String, String> {
    if clip.cues.len() > MAX_CUES {
        return Err("cues".into());
    }
    let cues = if clip.ended {
        "[]".to_string()
    } else {
        cue_json(&clip.cues)?
    };
    let duration = if clip.ended {
        finite(0.0, "duration")?
    } else {
        finite(clip.duration_s, "duration")?
    };

    let mut line = Obj::new();
    line.field("magic", "\"PSTF\"");
    line.field("version", "1");
    line.field("seq", &json_u64(clip.seq));
    line.field("clip", &json_u64(clip.clip));
    line.field("ended", if clip.ended { "true" } else { "false" });
    line.field("playheadOriginNs", &json_u64(clip.playhead_origin_ns));
    line.field("latencyNs", &json_u64(clip.latency_ns));
    line.field("durationS", &duration);
    line.field(
        "fadeS",
        &serde_json::to_string(&FADE_S).map_err(|_| "fade".to_string())?,
    );
    line.field("cues", &cues);
    Ok(line.finish())
}

fn check_grid(heat: &StageHeat) -> Result<(), String> {
    if !(1..=MAX_COLS).contains(&heat.cols)
        || !(1..=MAX_ROWS).contains(&heat.rows)
        || heat.cell_px < 1
    {
        return Err("heat grid".into());
    }
    let n = heat.cols as usize * heat.rows as usize;
    if heat.values.len() != n {
        return Err("heat values".into());
    }
    Ok(())
}

/// Three decimal places. `1.23456` encodes as `1.235`.
fn heat_values(values: &[f32]) -> Result<String, String> {
    let mut s = String::with_capacity(values.len() * 6 + 2);
    s.push('[');
    for (i, v) in values.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        if !v.is_finite() {
            return Err("heat values".into());
        }
        let rounded = (*v as f64 * 1000.0).round() / 1000.0;
        s.push_str(&serde_json::to_string(&rounded).map_err(|_| "heat values".to_string())?);
    }
    s.push(']');
    Ok(s)
}

fn kept_marks(marks: &[StageMark]) -> Result<String, String> {
    let mut kept = Vec::new();
    for mark in marks {
        if mark.w <= 0.0 || mark.h <= 0.0 {
            continue;
        }
        kept.push(mark);
    }
    if kept.len() > MAX_MARKS {
        return Err("marks".into());
    }
    let mut s = String::from("[");
    for (i, mark) in kept.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let mut obj = Obj::new();
        obj.field("id", &json_str(&mark.id));
        obj.field("u", &finite(mark.u, "marks")?);
        obj.field("v", &finite(mark.v, "marks")?);
        obj.field("w", &finite(mark.w, "marks")?);
        obj.field("h", &finite(mark.h, "marks")?);
        obj.field("x", &json_i64(mark.x as i64));
        obj.field("y", &json_i64(mark.y as i64));
        obj.field("pixelW", &json_i64(mark.pixel_w as i64));
        obj.field("pixelH", &json_i64(mark.pixel_h as i64));
        s.push_str(&obj.finish());
    }
    s.push(']');
    Ok(s)
}

fn aim_json(aim: Option<&StageAim>) -> Result<String, String> {
    let Some(aim) = aim else {
        return Ok("null".to_string());
    };
    let mut obj = Obj::new();
    obj.field("id", &json_str(&aim.id));
    obj.field("u", &finite(aim.u, "aim")?);
    obj.field("v", &finite(aim.v, "aim")?);
    obj.field("w", &finite(aim.w, "aim")?);
    obj.field("h", &finite(aim.h, "aim")?);
    Ok(obj.finish())
}

fn cue_json(cues: &[Cue]) -> Result<String, String> {
    let mut s = String::from("[");
    for (i, cue) in cues.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let letter = cue.shape.chars().next().unwrap_or('X');
        let jaw = (shape_target(letter).jaw as f64 * 1000.0).round() / 1000.0;
        let mut obj = Obj::new();
        obj.field("start", &finite(cue.start, "cues")?);
        obj.field("end", &finite(cue.end, "cues")?);
        obj.field(
            "jaw",
            &serde_json::to_string(&jaw).map_err(|_| "cues".to_string())?,
        );
        obj.field("shape", &json_str(&cue.shape));
        s.push_str(&obj.finish());
    }
    s.push(']');
    Ok(s)
}

/// Disc center: `(x + edge / 2) / screen`.
fn ratio(x: i32, edge: i32, screen: u32) -> Result<String, String> {
    let u = (x as f64 + edge as f64 / 2.0) / screen as f64;
    if !u.is_finite() {
        return Err("seat".into());
    }
    serde_json::to_string(&u).map_err(|_| "seat".into())
}

fn finite(v: f32, what: &str) -> Result<String, String> {
    if !v.is_finite() {
        return Err(what.into());
    }
    serde_json::to_string(&(v as f64)).map_err(|_| what.into())
}

fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
}

fn json_u64(n: u64) -> String {
    n.to_string()
}

fn json_i64(n: i64) -> String {
    n.to_string()
}

struct Obj {
    buf: String,
    first: bool,
}

impl Obj {
    fn new() -> Self {
        Self {
            buf: String::from("{"),
            first: true,
        }
    }

    fn field(&mut self, key: &str, value: &str) {
        if !self.first {
            self.buf.push(',');
        }
        self.first = false;
        self.buf.push('"');
        self.buf.push_str(key);
        self.buf.push_str("\":");
        self.buf.push_str(value);
    }

    fn finish(mut self) -> String {
        self.buf.push('}');
        self.buf
    }
}

/// What the overlay is handing the stage. `Quiet` stores nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleKind {
    Visible,
    Hide,
    Quiet,
}

/// One observation. `heat` is borrowed so a shut gate does not copy the cells.
pub struct StageSample<'a> {
    pub kind: SampleKind,
    pub sampled_ns: u64,
    pub screen_w: u32,
    pub screen_h: u32,
    pub cols: u32,
    pub rows: u32,
    pub cell_px: u32,
    pub heat: &'a [f32],
    pub seat_x: i32,
    pub seat_y: i32,
    pub seat_edge: i32,
    pub marks: Vec<StageMark>,
    pub aim: Option<StageAim>,
    pub talking: bool,
    pub gesture_theta: f32,
    pub gesture_yaw: f32,
    pub presence_id: Option<String>,
}

impl From<crate::speech::StageFace> for FaceClip {
    fn from(face: crate::speech::StageFace) -> Self {
        Self {
            seq: 0,
            clip: face.clip,
            ended: face.ended,
            playhead_origin_ns: face.playhead_origin_ns,
            latency_ns: face.latency_ns,
            duration_s: face.duration_s,
            cues: face.cues,
        }
    }
}

/// Aim marks only, in `visible_aim_ids` order, at most three.
/// A companion id that is not in that list is left out.
pub fn marks_for_aims(
    aim_ids: &[String],
    interests: &[(String, crate::highlight::UvBox)],
    screen_w: u32,
    screen_h: u32,
) -> Vec<StageMark> {
    let mut marks = Vec::new();
    for id in aim_ids {
        if marks.len() == MAX_MARKS {
            break;
        }
        let Some((_, box_)) = interests.iter().find(|(key, _)| key == id) else {
            continue;
        };
        let (x, y, pixel_w, pixel_h) = crate::highlight::to_pixels(*box_, screen_w, screen_h);
        marks.push(StageMark {
            id: id.clone(),
            u: box_.u,
            v: box_.v,
            w: box_.w,
            h: box_.h,
            x,
            y,
            pixel_w,
            pixel_h,
        });
    }
    marks
}

/// `None` for unset, empty, `"0"`, and the two on-values. Anything else is the one log line.
pub fn unpublished_notice(value: &str) -> Option<String> {
    if value.is_empty() || value == "0" || stage_choice(Some(value)) == StageChoice::On {
        None
    } else {
        Some(format!(
            "[stage] PRESENCE_STAGE={value}; the stage stays unpublished"
        ))
    }
}

pub fn resolve_stage_socket(override_path: Option<&str>, presence: &Path) -> PathBuf {
    if let Some(over) = override_path {
        if !over.is_empty() {
            return PathBuf::from(over);
        }
    }
    presence.with_file_name("stage.sock")
}

pub fn stage_socket_path() -> PathBuf {
    let over = std::env::var("PRESENCE_STAGE_SOCKET").ok();
    resolve_stage_socket(over.as_deref(), &crate::socket_path())
}

/// Bind when the choice is on. A failed bind logs once and returns an off hub.
/// Unset, empty, and `"0"` log nothing.
pub fn open_from_env() -> StageHub {
    let raw = std::env::var("PRESENCE_STAGE").ok();
    if stage_choice(raw.as_deref()) != StageChoice::On {
        if let Some(value) = raw.as_deref() {
            if let Some(line) = unpublished_notice(value) {
                eprintln!("{line}");
            }
        }
        return StageHub::off();
    }
    #[cfg(target_os = "linux")]
    {
        let path = stage_socket_path();
        match StageHub::bind(&path) {
            Ok(hub) => {
                println!("[stage] publishing {}", path.display());
                hub
            }
            Err(err) => {
                eprintln!("[stage] bind failed: {err}");
                StageHub::off()
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        eprintln!("[stage] mac: not bound");
        StageHub::off()
    }
}

struct Shared {
    heat: Mutex<Option<StageSnapshot>>,
    face: Mutex<Option<FaceClip>>,
    next_due_ns: AtomicU64,
    pstg_seq: AtomicU64,
    pstf_seq: AtomicU64,
    frame: AtomicU64,
    stop: AtomicBool,
    wake: RawFd,
    #[cfg(test)]
    encode_hold: Mutex<Option<Arc<std::sync::Barrier>>>,
}

/// The stage socket and its two slots. `Off` binds nothing.
pub struct StageHub {
    on: bool,
    shared: Arc<Shared>,
    path: Option<PathBuf>,
    join: Option<JoinHandle<()>>,
}

impl StageHub {
    pub fn off() -> Self {
        Self {
            on: false,
            shared: Arc::new(Shared {
                heat: Mutex::new(None),
                face: Mutex::new(None),
                next_due_ns: AtomicU64::new(0),
                pstg_seq: AtomicU64::new(0),
                pstf_seq: AtomicU64::new(0),
                frame: AtomicU64::new(0),
                stop: AtomicBool::new(false),
                wake: -1,
                #[cfg(test)]
                encode_hold: Mutex::new(None),
            }),
            path: None,
            join: None,
        }
    }

    pub fn is_on(&self) -> bool {
        self.on
    }

    pub(crate) fn due(&self, now_ns: u64) -> bool {
        now_ns >= self.shared.next_due_ns.load(Ordering::Acquire)
    }

    pub(crate) fn store_visible(&self, sample: &StageSample<'_>, values: Vec<f32>) {
        self.store(snapshot_from(sample, values, false));
    }

    pub(crate) fn store_hidden(&self, sample: &StageSample<'_>) {
        self.store(snapshot_from(sample, Vec::new(), true));
    }

    fn store(&self, mut snap: StageSnapshot) {
        snap.frame = self
            .shared
            .frame
            .fetch_add(1, Ordering::AcqRel)
            .saturating_add(1);
        *self.shared.heat.lock().expect("stage heat") = Some(snap);
        self.wake();
    }

    pub fn offer_face(&self, clip: FaceClip) {
        if !self.on {
            return;
        }
        *self.shared.face.lock().expect("stage face") = Some(clip);
        self.wake();
    }

    fn wake(&self) {
        if self.shared.wake < 0 {
            return;
        }
        let one: u64 = 1;
        unsafe {
            libc::write(
                self.shared.wake,
                &one as *const u64 as *const libc::c_void,
                std::mem::size_of::<u64>(),
            );
        }
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn bind(path: &Path) -> io::Result<Self> {
        let listener = OwnedFd::new(bind_seqpacket(path)?);
        let wake = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        if wake < 0 {
            let err = io::Error::last_os_error();
            let _ = std::fs::remove_file(path);
            return Err(err);
        }
        let shared = Arc::new(Shared {
            heat: Mutex::new(None),
            face: Mutex::new(None),
            next_due_ns: AtomicU64::new(0),
            pstg_seq: AtomicU64::new(0),
            pstf_seq: AtomicU64::new(0),
            frame: AtomicU64::new(0),
            stop: AtomicBool::new(false),
            wake,
            #[cfg(test)]
            encode_hold: Mutex::new(None),
        });
        let thread_shared = Arc::clone(&shared);
        let handle = match std::thread::Builder::new()
            .name("stage".into())
            .spawn(move || serve(listener, thread_shared))
        {
            Ok(handle) => handle,
            Err(err) => {
                unsafe { libc::close(wake) };
                let _ = std::fs::remove_file(path);
                return Err(err);
            }
        };
        Ok(Self {
            on: true,
            shared,
            path: Some(path.to_path_buf()),
            join: Some(handle),
        })
    }

    #[cfg(test)]
    fn heat_is_empty(&self) -> bool {
        self.shared.heat.lock().expect("stage heat").is_none()
    }

    #[cfg(test)]
    fn face_is_empty(&self) -> bool {
        self.shared.face.lock().expect("stage face").is_none()
    }

    #[cfg(test)]
    fn arm_encode_hold(&self, barrier: Arc<std::sync::Barrier>) {
        *self.shared.encode_hold.lock().expect("stage hold") = Some(barrier);
    }
}

impl Drop for StageHub {
    fn drop(&mut self) {
        if !self.on {
            return;
        }
        self.shared.stop.store(true, Ordering::Release);
        self.wake();
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
        if self.shared.wake >= 0 {
            unsafe { libc::close(self.shared.wake) };
        }
        if let Some(path) = &self.path {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn snapshot_from(sample: &StageSample<'_>, values: Vec<f32>, hidden: bool) -> StageSnapshot {
    StageSnapshot {
        seq: 0,
        frame: 0,
        sampled_ns: sample.sampled_ns,
        hidden,
        screen_w: sample.screen_w,
        screen_h: sample.screen_h,
        heat: StageHeat {
            cols: sample.cols,
            rows: sample.rows,
            cell_px: sample.cell_px,
            values,
        },
        marks: if hidden {
            Vec::new()
        } else {
            sample.marks.clone()
        },
        seat: StageSeat {
            x: sample.seat_x,
            y: sample.seat_y,
            edge: sample.seat_edge,
        },
        aim: if hidden { None } else { sample.aim.clone() },
        talking: sample.talking,
        gesture_theta: sample.gesture_theta,
        gesture_yaw: sample.gesture_yaw,
        presence_id: sample.presence_id.clone(),
    }
}

#[cfg(target_os = "linux")]
struct OwnedFd(RawFd);

#[cfg(target_os = "linux")]
impl OwnedFd {
    fn new(fd: RawFd) -> Self {
        Self(fd)
    }
}

#[cfg(target_os = "linux")]
impl Drop for OwnedFd {
    fn drop(&mut self) {
        if self.0 >= 0 {
            unsafe { libc::close(self.0) };
            self.0 = -1;
        }
    }
}

#[cfg(target_os = "linux")]
fn bind_seqpacket(path: &Path) -> io::Result<RawFd> {
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let fd = unsafe {
        libc::socket(
            libc::AF_UNIX,
            libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
            0,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let mut addr: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    let len = match sun_len(&mut addr, path) {
        Ok(len) => len,
        Err(err) => {
            unsafe { libc::close(fd) };
            return Err(err);
        }
    };
    if unsafe { libc::bind(fd, &addr as *const _ as *const libc::sockaddr, len) } < 0 {
        let err = io::Error::last_os_error();
        unsafe { libc::close(fd) };
        return Err(err);
    }
    if unsafe { libc::listen(fd, 4) } < 0 {
        let err = io::Error::last_os_error();
        unsafe { libc::close(fd) };
        let _ = std::fs::remove_file(path);
        return Err(err);
    }
    if let Err(err) = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)) {
        unsafe { libc::close(fd) };
        let _ = std::fs::remove_file(path);
        return Err(err);
    }
    Ok(fd)
}

#[cfg(target_os = "linux")]
fn sun_len(addr: &mut libc::sockaddr_un, path: &Path) -> io::Result<libc::socklen_t> {
    let bytes = path.as_os_str().as_bytes();
    if bytes.len() + 1 > addr.sun_path.len() {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "stage socket path is too long",
        ));
    }
    addr.sun_family = libc::AF_UNIX as libc::sa_family_t;
    for (i, b) in bytes.iter().enumerate() {
        addr.sun_path[i] = *b as libc::c_char;
    }
    Ok((std::mem::size_of::<libc::sa_family_t>() + bytes.len() + 1) as libc::socklen_t)
}

/// One datagram. `MSG_DONTWAIT | MSG_NOSIGNAL`: a full buffer is `EAGAIN`, not a signal.
#[cfg(target_os = "linux")]
pub(crate) fn send_datagram(fd: RawFd, bytes: &[u8]) -> io::Result<()> {
    if bytes.is_empty() {
        return Ok(());
    }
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
        return Err(io::Error::new(ErrorKind::WriteZero, "short stage datagram"));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn would_block(err: &io::Error) -> bool {
    err.kind() == ErrorKind::WouldBlock
        || err.raw_os_error() == Some(libc::EAGAIN)
        || err.raw_os_error() == Some(libc::EWOULDBLOCK)
}

#[cfg(target_os = "linux")]
enum Send {
    Done,
    Blocked,
    Dead,
}

#[cfg(target_os = "linux")]
fn same_face(held: &FaceClip, sent: &FaceClip) -> bool {
    held.clip == sent.clip
        && held.ended == sent.ended
        && held.playhead_origin_ns == sent.playhead_origin_ns
        && held.cues == sent.cues
}

#[cfg(target_os = "linux")]
fn serve(listener: OwnedFd, shared: Arc<Shared>) {
    let mut peer: Option<OwnedFd> = None;
    let mut scratch = vec![0u8; 4096];
    while !shared.stop.load(Ordering::Acquire) {
        let peer_fd = peer.as_ref().map(|fd| fd.0).unwrap_or(-1);
        let mut polls = [
            libc::pollfd {
                fd: listener.0,
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: shared.wake,
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: peer_fd,
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        let nfd: libc::nfds_t = if peer_fd >= 0 { 3 } else { 2 };
        let _ = unsafe { libc::poll(polls.as_mut_ptr(), nfd, 20) };
        if shared.stop.load(Ordering::Acquire) {
            break;
        }
        if shared.wake >= 0 && polls[1].revents != 0 {
            let mut buf = [0u8; 8];
            unsafe {
                libc::read(shared.wake, buf.as_mut_ptr().cast(), buf.len());
            }
        }
        while let Some(fd) = accept_one(listener.0) {
            peer = Some(OwnedFd::new(fd));
        }
        let Some(fd) = peer.as_ref().map(|item| item.0) else {
            continue;
        };
        if !discard(fd, &mut scratch) {
            peer = None;
            continue;
        }
        match send_face(fd, &shared) {
            Send::Dead => {
                peer = None;
                continue;
            }
            Send::Blocked => continue,
            Send::Done => {}
        }
        if matches!(send_heat(fd, &shared), Send::Dead) {
            peer = None;
        }
    }
}

#[cfg(target_os = "linux")]
fn accept_one(listener: RawFd) -> Option<RawFd> {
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

#[cfg(target_os = "linux")]
fn discard(fd: RawFd, buf: &mut [u8]) -> bool {
    loop {
        let n = unsafe { libc::recv(fd, buf.as_mut_ptr().cast(), buf.len(), libc::MSG_DONTWAIT) };
        if n > 0 {
            continue;
        }
        if n == 0 {
            return false;
        }
        let err = io::Error::last_os_error();
        if would_block(&err) {
            return true;
        }
        return false;
    }
}

#[cfg(target_os = "linux")]
fn send_face(fd: RawFd, shared: &Shared) -> Send {
    let event = shared.face.lock().expect("stage face").clone();
    let Some(mut event) = event else {
        return Send::Done;
    };
    event.seq = shared.pstf_seq.load(Ordering::Acquire).saturating_add(1);
    let line = match face_line(&event) {
        Ok(line) => line,
        Err(_) => {
            let mut slot = shared.face.lock().expect("stage face");
            if slot.as_ref().is_some_and(|held| same_face(held, &event)) {
                *slot = None;
            }
            return Send::Done;
        }
    };
    match send_datagram(fd, line.as_bytes()) {
        Ok(()) => {
            shared.pstf_seq.fetch_add(1, Ordering::Release);
            let mut slot = shared.face.lock().expect("stage face");
            if slot.as_ref().is_some_and(|held| same_face(held, &event)) {
                *slot = None;
            }
            Send::Done
        }
        Err(err) if would_block(&err) => Send::Blocked,
        Err(_) => Send::Dead,
    }
}

#[cfg(target_os = "linux")]
fn send_heat(fd: RawFd, shared: &Shared) -> Send {
    let snap = {
        let mut slot = shared.heat.lock().expect("stage heat");
        slot.take()
    };
    let Some(mut snap) = snap else {
        return Send::Done;
    };
    #[cfg(test)]
    if let Some(barrier) = shared.encode_hold.lock().expect("stage hold").take() {
        barrier.wait();
    }
    snap.seq = shared.pstg_seq.load(Ordering::Acquire).saturating_add(1);
    let line = match stage_line(&snap) {
        Ok(line) => line,
        Err(_) => return Send::Done,
    };
    // Shut the gate before the kernel queues the datagram, so a reader that
    // wakes inside `send` cannot store a second grid in this window. A failed
    // send opens the gate again. The successful path then sets it to 100 ms
    // after the write.
    let provisional = crate::monotonic_ns().saturating_add(GATE_NS);
    shared.next_due_ns.store(provisional, Ordering::Release);
    match send_datagram(fd, line.as_bytes()) {
        Ok(()) => {
            shared.pstg_seq.fetch_add(1, Ordering::Release);
            let due = crate::monotonic_ns().saturating_add(GATE_NS);
            shared.next_due_ns.store(due, Ordering::Release);
            Send::Done
        }
        Err(err) if would_block(&err) => {
            shared.next_due_ns.store(0, Ordering::Release);
            Send::Done
        }
        Err(_) => {
            shared.next_due_ns.store(0, Ordering::Release);
            Send::Dead
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::io::ErrorKind;
    use std::os::fd::RawFd;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    fn parse(line: &str) -> serde_json::Value {
        assert!(!line.ends_with('\n'), "no trailing newline");
        serde_json::from_str(line).expect("json")
    }

    fn keys_in_order(line: &str, keys: &[&str]) {
        let mut from = 0;
        for key in keys {
            let needle = format!("\"{key}\":");
            let found = line[from..]
                .find(&needle)
                .unwrap_or_else(|| panic!("missing {key}"));
            from += found + needle.len();
        }
    }

    fn grid(first: f32, n: usize) -> StageHeat {
        let mut values = vec![0.0; n];
        if n > 0 {
            values[0] = first;
        }
        StageHeat {
            cols: 48,
            rows: 27,
            cell_px: 40,
            values,
        }
    }

    fn mark(w: f32, h: f32) -> StageMark {
        StageMark {
            id: "lc-1".into(),
            u: 0.1,
            v: 0.2,
            w,
            h,
            x: 192,
            y: 216,
            pixel_w: 576,
            pixel_h: 43,
        }
    }

    fn snap(hidden: bool) -> StageSnapshot {
        StageSnapshot {
            seq: 4,
            frame: 4410,
            sampled_ns: 88_001,
            hidden,
            screen_w: 1920,
            screen_h: 1080,
            heat: grid(1.23456, 48 * 27),
            marks: vec![mark(0.3, 0.04), mark(0.0, 0.04)],
            seat: StageSeat {
                x: 560,
                y: 360,
                edge: 220,
            },
            aim: Some(StageAim {
                id: "lc-1".into(),
                u: 0.1,
                v: 0.2,
                w: 0.3,
                h: 0.04,
            }),
            talking: false,
            gesture_theta: 0.0,
            gesture_yaw: 0.0,
            presence_id: Some("p-abc".into()),
        }
    }

    #[test]
    fn ao0_choice() {
        assert_eq!(stage_choice(None), StageChoice::Off);
        assert_eq!(stage_choice(Some("")), StageChoice::Off);
        assert_eq!(stage_choice(Some("0")), StageChoice::Off);
        assert_eq!(stage_choice(Some("1")), StageChoice::On);
        assert_eq!(stage_choice(Some("json")), StageChoice::On);
        assert_eq!(stage_choice(Some("udp")), StageChoice::Off);
    }

    #[test]
    fn ao0_pstg_rounds_the_first_cell() {
        let line = stage_line(&snap(false)).unwrap();
        assert!(line.starts_with("{\"magic\":\"PSTG\",\"version\":1,"));
        assert!(!line.contains("jawOpen"));
        keys_in_order(
            &line,
            &[
                "magic",
                "version",
                "seq",
                "frame",
                "sampledNs",
                "ttlMs",
                "hidden",
                "screenW",
                "screenH",
                "heat",
                "marks",
                "seat",
                "aim",
                "talking",
                "gestureTheta",
                "gestureYaw",
                "presenceId",
            ],
        );
        let v = parse(&line);
        assert_eq!(v["magic"], "PSTG");
        assert_eq!(v["version"], 1);
        assert_eq!(v["ttlMs"], 8000);
        assert_eq!(TTL_MS, crate::screen_text::MAX_AGE.as_millis() as u64);
        assert_eq!(v["seq"], 4);
        assert_eq!(v["frame"], 4410);
        assert_eq!(v["sampledNs"], 88_001);
        assert_eq!(v["heat"]["cols"], 48);
        assert_eq!(v["heat"]["rows"], 27);
        assert_eq!(v["heat"]["cellPx"], 40);
        let values = v["heat"]["values"].as_array().unwrap();
        assert_eq!(values.len(), 1296);
        assert_eq!(values[0].as_f64().unwrap(), 1.235);
        assert_eq!(v["marks"].as_array().unwrap().len(), 1);
        assert_eq!(v["marks"][0]["pixelW"], 576);
        assert_eq!(v["marks"][0]["x"], 192);
        let u = v["seat"]["u"].as_f64().unwrap();
        let expect = (560.0 + 220.0 / 2.0) / 1920.0;
        assert_eq!(u, expect);
        let vv = v["seat"]["v"].as_f64().unwrap();
        assert_eq!(vv, (360.0 + 220.0 / 2.0) / 1080.0);
        assert_eq!(v["presenceId"], "p-abc");

        let mut wide = snap(false);
        wide.heat.cols = 193;
        wide.heat.rows = 108;
        wide.heat.values = vec![0.0; 193 * 108];
        assert!(stage_line(&wide).is_err());
    }

    #[test]
    fn ao0_aim_null_and_hidden_tombstone() {
        let mut quiet = snap(false);
        quiet.aim = None;
        quiet.gesture_theta = 1.5;
        quiet.gesture_yaw = -0.5;
        quiet.presence_id = None;
        quiet.heat.values.pop();
        assert!(stage_line(&quiet).is_err());
        quiet.heat.values.push(0.0);

        let line = stage_line(&quiet).unwrap();
        let v = parse(&line);
        assert!(v["aim"].is_null());
        assert_eq!(v["gestureTheta"].as_f64().unwrap(), 1.5);
        assert_eq!(v["gestureYaw"].as_f64().unwrap(), -0.5);
        assert!(v["presenceId"].is_null());

        let mut hidden = snap(true);
        hidden.talking = true;
        let line = stage_line(&hidden).unwrap();
        let v = parse(&line);
        assert_eq!(v["hidden"], true);
        assert_eq!(v["heat"]["values"].as_array().unwrap().len(), 0);
        assert_eq!(v["marks"].as_array().unwrap().len(), 0);
        assert!(v["aim"].is_null());
        assert_eq!(v["screenW"], 1920);
        assert_eq!(v["screenH"], 1080);
        assert_eq!(v["talking"], true);
    }

    #[test]
    fn ao0_pstf_jaw_and_ended() {
        let clip = FaceClip {
            seq: 1,
            clip: 3,
            ended: false,
            playhead_origin_ns: 55_000,
            latency_ns: 0,
            duration_s: 1.2,
            cues: vec![Cue {
                start: 0.1,
                end: 0.4,
                shape: "D".into(),
            }],
        };
        let line = face_line(&clip).unwrap();
        assert!(line.starts_with("{\"magic\":\"PSTF\",\"version\":1,"));
        keys_in_order(
            &line,
            &[
                "magic",
                "version",
                "seq",
                "clip",
                "ended",
                "playheadOriginNs",
                "latencyNs",
                "durationS",
                "fadeS",
                "cues",
            ],
        );
        let v = parse(&line);
        assert_eq!(v["cues"][0]["jaw"].as_f64().unwrap(), 0.85);
        assert_eq!(v["cues"][0]["shape"], "D");
        assert_eq!(v["fadeS"].as_f64().unwrap(), 0.06);
        assert_eq!(v["playheadOriginNs"], 55_000);
        assert_eq!(v["clip"], 3);

        let mut over = clip.clone();
        over.cues = vec![Cue {
            start: 0.0,
            end: 0.1,
            shape: "Q".into(),
        }];
        let q = parse(&face_line(&over).unwrap());
        assert_eq!(q["cues"][0]["jaw"].as_f64().unwrap(), 0.0);

        let mut ended = clip.clone();
        ended.ended = true;
        ended.duration_s = 1.2;
        let v = parse(&face_line(&ended).unwrap());
        assert_eq!(v["ended"], true);
        assert_eq!(v["cues"].as_array().unwrap().len(), 0);
        assert_eq!(v["durationS"].as_f64().unwrap(), 0.0);

        let mut many = clip.clone();
        many.cues = vec![
            Cue {
                start: 0.0,
                end: 0.1,
                shape: "D".into()
            };
            512
        ];
        assert!(face_line(&many).is_ok());
        many.cues.push(Cue {
            start: 0.1,
            end: 0.2,
            shape: "D".into(),
        });
        assert_eq!(many.cues.len(), 513);
        assert!(face_line(&many).is_err());
    }

    #[test]
    fn ao1_overlay_stores_and_does_not_encode() {
        let src = include_str!("overlay.rs");
        assert!(src.contains("fn publish_stage"));
        assert!(!src.contains("stage_line"));
        assert!(!src.contains("face_line"));
        assert!(!src.contains("MSG_DONTWAIT"));
        let socket = include_str!("socket.rs");
        assert!(!socket.contains("stage.sock"));
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ao1-{name}-{}-{}",
            std::process::id(),
            crate::monotonic_ns()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn small_heat(first: f32) -> Vec<f32> {
        vec![first, 0.0, 0.0, 0.0]
    }

    fn visible<'a>(heat: &'a [f32], sampled_ns: u64) -> StageSample<'a> {
        StageSample {
            kind: SampleKind::Visible,
            sampled_ns,
            screen_w: 1920,
            screen_h: 1080,
            cols: 2,
            rows: 2,
            cell_px: 40,
            heat,
            seat_x: 560,
            seat_y: 360,
            seat_edge: 220,
            marks: vec![mark(0.3, 0.04)],
            aim: None,
            talking: false,
            gesture_theta: 0.25,
            gesture_yaw: -0.1,
            presence_id: None,
        }
    }

    fn connect_retry(path: &Path) -> RawFd {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            match connect_seqpacket(path) {
                Ok(fd) => return fd,
                Err(_) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(err) => panic!("connect {}: {err}", path.display()),
            }
        }
    }

    fn connect_seqpacket(path: &Path) -> io::Result<RawFd> {
        let fd =
            unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC, 0) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut addr: libc::sockaddr_un = unsafe { std::mem::zeroed() };
        let len = match sun_len(&mut addr, path) {
            Ok(len) => len,
            Err(err) => {
                unsafe { libc::close(fd) };
                return Err(err);
            }
        };
        if unsafe { libc::connect(fd, &addr as *const _ as *const libc::sockaddr, len) } < 0 {
            let err = io::Error::last_os_error();
            unsafe { libc::close(fd) };
            return Err(err);
        }
        Ok(fd)
    }

    fn recv_one(fd: RawFd, timeout_ms: i32) -> io::Result<Vec<u8>> {
        let mut poll = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let n = unsafe { libc::poll(&mut poll, 1, timeout_ms) };
        if n == 0 {
            return Err(io::Error::new(ErrorKind::TimedOut, "stage recv"));
        }
        if n < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut buf = vec![0u8; 256 * 1024];
        let got = unsafe { libc::recv(fd, buf.as_mut_ptr().cast(), buf.len(), libc::MSG_DONTWAIT) };
        if got < 0 {
            return Err(io::Error::last_os_error());
        }
        buf.truncate(got as usize);
        Ok(buf)
    }

    fn close_fd(fd: RawFd) {
        unsafe { libc::close(fd) };
    }

    #[test]
    fn ao1_off_publishes_nothing() {
        let dir = scratch("off");
        let path = dir.join("stage.sock");
        let hub = StageHub::off();
        let heat = small_heat(1.0);
        crate::overlay::publish_stage(&hub, &visible(&heat, 10));
        hub.offer_face(FaceClip {
            seq: 0,
            clip: 1,
            ended: false,
            playhead_origin_ns: 1,
            latency_ns: 0,
            duration_s: 0.2,
            cues: vec![],
        });
        assert!(!hub.is_on());
        assert!(hub.heat_is_empty());
        assert!(hub.face_is_empty());
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ao1_choice_lines_and_path() {
        assert_eq!(unpublished_notice(""), None);
        assert_eq!(unpublished_notice("0"), None);
        assert_eq!(unpublished_notice("1"), None);
        assert_eq!(unpublished_notice("json"), None);
        assert_eq!(
            unpublished_notice("udp").as_deref(),
            Some("[stage] PRESENCE_STAGE=udp; the stage stays unpublished")
        );
        let presence = PathBuf::from("/var/p/presence.sock");
        assert_eq!(
            resolve_stage_socket(None, &presence),
            PathBuf::from("/var/p/stage.sock")
        );
        assert_eq!(
            resolve_stage_socket(Some(""), &presence),
            PathBuf::from("/var/p/stage.sock")
        );
        assert_eq!(
            resolve_stage_socket(Some("/tmp/custom.sock"), &presence),
            PathBuf::from("/tmp/custom.sock")
        );
    }

    #[test]
    fn ao1_marks_follow_aim_ids() {
        let box_ = |u| crate::highlight::UvBox {
            u,
            v: 0.2,
            w: 0.1,
            h: 0.04,
        };
        let interests = vec![
            ("comp".into(), box_(0.1)),
            ("a".into(), box_(0.2)),
            ("b".into(), box_(0.3)),
            ("c".into(), box_(0.4)),
            ("d".into(), box_(0.5)),
        ];
        let ids = vec!["b".into(), "a".into(), "d".into(), "c".into()];
        let marks = marks_for_aims(&ids, &interests, 1920, 1080);
        assert_eq!(marks.len(), 3);
        assert_eq!(marks[0].id, "b");
        assert_eq!(marks[1].id, "a");
        assert_eq!(marks[2].id, "d");
        assert!(marks.iter().all(|m| m.id != "comp" && m.id != "c"));
        let (x, y, w, h) = crate::highlight::to_pixels(box_(0.3), 1920, 1080);
        assert_eq!(
            (marks[0].x, marks[0].y, marks[0].pixel_w, marks[0].pixel_h),
            (x, y, w, h)
        );
    }

    #[test]
    fn ao1_pstg_one_datagram_and_encode_after_release() {
        let dir = scratch("pstg");
        let path = dir.join("stage.sock");
        let hub = StageHub::bind(&path).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let client = connect_retry(&path);
        let barrier = Arc::new(std::sync::Barrier::new(2));
        hub.arm_encode_hold(Arc::clone(&barrier));
        let heat = small_heat(1.23456);
        crate::overlay::publish_stage(&hub, &visible(&heat, 111));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while !hub.heat_is_empty() {
            assert!(
                std::time::Instant::now() < deadline,
                "observation was not taken"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(
            recv_one(client, 0).is_err(),
            "encoded while the test still held the turn"
        );
        barrier.wait();
        let bytes = recv_one(client, 1000).unwrap();
        let line = std::str::from_utf8(&bytes).unwrap();
        assert!(!line.ends_with('\n'));
        let v = parse(line);
        assert_eq!(v["magic"], "PSTG");
        assert_eq!(v["version"], 1);
        assert_eq!(v["seq"], 1);
        assert_eq!(v["frame"], 1);
        assert_eq!(v["sampledNs"], 111);
        assert_eq!(v["heat"]["values"].as_array().unwrap().len(), 4);
        assert_eq!(v["heat"]["values"][0].as_f64().unwrap(), 1.235);
        assert!(v.get("jawOpen").is_none());

        let again = small_heat(2.0);
        crate::overlay::publish_stage(&hub, &visible(&again, 222));
        assert!(
            hub.heat_is_empty(),
            "a grid inside the 100 ms window is not stored"
        );
        assert!(recv_one(client, 40).is_err());
        std::thread::sleep(std::time::Duration::from_millis(120));
        crate::overlay::publish_stage(&hub, &visible(&again, 333));
        let second = recv_one(client, 1000).unwrap();
        let v2 = parse(std::str::from_utf8(&second).unwrap());
        assert_eq!(v2["sampledNs"], 333);
        assert_eq!(v2["frame"], 2);
        assert_eq!(v2["seq"], 2);
        close_fd(client);
        drop(hub);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ao1_eagain_then_one_object() {
        let dir = scratch("again");
        let path = dir.join("stage.sock");
        let listener = bind_seqpacket(&path).unwrap();
        let client = connect_retry(&path);
        let server = accept_one(listener).expect("accept");
        let payload = vec![0x61u8; 4096];
        let mut blocked = false;
        for _ in 0..100_000 {
            match send_datagram(server, &payload) {
                Ok(()) => {}
                Err(err) if would_block(&err) => {
                    blocked = true;
                    break;
                }
                Err(err) => panic!("{err}"),
            }
        }
        assert!(blocked, "send buffer did not return EAGAIN");
        loop {
            match recv_one(client, 20) {
                Ok(_) => {}
                Err(_) => break,
            }
        }
        let line = stage_line(&snap(false)).unwrap();
        send_datagram(server, line.as_bytes()).unwrap();
        let got = recv_one(client, 1000).unwrap();
        assert_eq!(got, line.as_bytes());
        let v = parse(std::str::from_utf8(&got).unwrap());
        assert!(v["magic"] == "PSTG" || v["magic"] == "PSTF");
        close_fd(server);
        close_fd(client);
        close_fd(listener);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ao1_pstf_replaces_unsent_and_ends() {
        let dir = scratch("pstf");
        let path = dir.join("stage.sock");
        let hub = StageHub::bind(&path).unwrap();
        let mut speaker = crate::speech::Speaker::new(crate::speech::SpeechConfig::from_env());
        let face = crate::speech::faceanim::FaceAnim {
            version: 1,
            mapping_version: 1,
            duration: 1.2,
            cues: vec![Cue {
                start: 0.1,
                end: 0.4,
                shape: "D".into(),
            }],
        };
        speaker.arm_stage_clip(face.clone());
        let (start, origin) = speaker.stage_playhead().unwrap();
        let first = speaker.take_stage_face().unwrap();
        assert_eq!(first.playhead_origin_ns, origin);
        let skew =
            crate::monotonic_ns() as i128 - origin as i128 - start.elapsed().as_nanos() as i128;
        assert!(
            skew.abs() < 1_000_000,
            "playhead {skew} ns from Playing.start"
        );
        hub.offer_face(first.into());
        let later = crate::speech::faceanim::FaceAnim {
            version: 1,
            mapping_version: 1,
            duration: 0.5,
            cues: vec![Cue {
                start: 0.0,
                end: 0.2,
                shape: "B".into(),
            }],
        };
        speaker.arm_stage_clip(later);
        let second = speaker.take_stage_face().unwrap();
        assert_eq!(second.clip, 2);
        let origin2 = second.playhead_origin_ns;
        hub.offer_face(second.into());
        let client = connect_retry(&path);
        let bytes = recv_one(client, 1000).unwrap();
        let v = parse(std::str::from_utf8(&bytes).unwrap());
        assert_eq!(v["magic"], "PSTF");
        assert_eq!(v["clip"], 2);
        assert_eq!(v["ended"], false);
        assert_eq!(v["playheadOriginNs"], origin2);
        assert!(
            recv_one(client, 30).is_err(),
            "the unsent first clip was replaced"
        );

        speaker.finish_stage_clip();
        let end = speaker.take_stage_face().unwrap();
        assert!(end.ended);
        hub.offer_face(end.into());
        let ended = parse(std::str::from_utf8(&recv_one(client, 1000).unwrap()).unwrap());
        assert_eq!(ended["ended"], true);
        assert_eq!(ended["cues"].as_array().unwrap().len(), 0);

        let heat = small_heat(0.0);
        std::thread::sleep(std::time::Duration::from_millis(120));
        crate::overlay::publish_stage(&hub, &visible(&heat, 90));
        let pstg = parse(std::str::from_utf8(&recv_one(client, 1000).unwrap()).unwrap());
        assert_eq!(pstg["magic"], "PSTG");
        assert!(pstg.get("jawOpen").is_none());
        close_fd(client);
        drop(hub);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ao1_hide_edge_is_one_tombstone() {
        let dir = scratch("hide");
        let path = dir.join("stage.sock");
        let hub = StageHub::bind(&path).unwrap();
        let client = connect_retry(&path);
        let heat = small_heat(0.2);
        crate::overlay::publish_stage(&hub, &visible(&heat, 10));
        let first = parse(std::str::from_utf8(&recv_one(client, 1000).unwrap()).unwrap());
        assert_eq!(first["hidden"], false);
        let mut tomb = visible(&[], 20);
        tomb.kind = SampleKind::Hide;
        crate::overlay::publish_stage(&hub, &tomb);
        let hidden = parse(std::str::from_utf8(&recv_one(client, 1000).unwrap()).unwrap());
        assert_eq!(hidden["hidden"], true);
        assert_eq!(hidden["heat"]["values"].as_array().unwrap().len(), 0);
        assert_eq!(hidden["marks"].as_array().unwrap().len(), 0);
        assert!(hidden["aim"].is_null());
        assert_eq!(hidden["screenW"], 1920);
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_millis(100) {
            let mut quiet = visible(&heat, 30);
            quiet.kind = SampleKind::Quiet;
            crate::overlay::publish_stage(&hub, &quiet);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(recv_one(client, 20).is_err());
        close_fd(client);
        drop(hub);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
