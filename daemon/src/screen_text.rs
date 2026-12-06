//! Perceptual memory of the words on the glass.
//!
//! The capture clock stays 10 Hz. This actor is not on that clock. It takes
//! one reused shared-memory copy when it is free, runs Tesseract (or the
//! TensorRT shim when `PRESENCE_SCREEN_TEXT=trt`), and posts one
//! frame-coherent message: columns of equal length, every word from that
//! single copy. The overlay loop does not wait. A query reads the latest
//! complete message, and a message older than [`MAX_AGE`] is not offered.

use crate::actors::ingress::screen_wlr::WlrScreenSource;
use crate::actors::ingress::{FrameSource, IngressFrame};
use serde_json::{json, Value};
use std::ffi::CString;
use std::os::raw::c_char;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// How long a posted message may be offered. The pixels are older by `workedMs`.
pub const MAX_AGE: Duration = Duration::from_secs(8);
/// Do not start another copy sooner than the engine's capture interval.
const MIN_GAP: Duration = Duration::from_millis(100);

/// Disc rectangle and the engine capture counter. The overlay writes these.
/// The worker only reads them.
pub struct GlassStamp {
    pub frame: AtomicU64,
    pub disc_x: AtomicI32,
    pub disc_y: AtomicI32,
    pub disc_side: AtomicI32,
}

impl GlassStamp {
    pub fn new() -> Self {
        Self {
            frame: AtomicU64::new(0),
            disc_x: AtomicI32::new(0),
            disc_y: AtomicI32::new(0),
            disc_side: AtomicI32::new(0),
        }
    }
}

/// One finished reading. Columns share one length and one capture.
#[derive(Clone)]
pub struct Reading {
    pub seq: u64,
    pub engine_frame: u64,
    pub at: Instant,
    pub worked: Duration,
    pub width: u32,
    pub height: u32,
    pub text: Vec<String>,
    pub x: Vec<i32>,
    pub y: Vec<i32>,
    pub w: Vec<i32>,
    pub h: Vec<i32>,
    pub conf: Vec<f32>,
}

impl Reading {
    pub fn coherent(&self) -> bool {
        let n = self.text.len();
        self.x.len() == n && self.y.len() == n && self.w.len() == n && self.h.len() == n && self.conf.len() == n
    }
}

pub struct TextMemory {
    reading: Mutex<Option<Reading>>,
    glass: Arc<GlassStamp>,
}

impl TextMemory {
    pub fn new(glass: Arc<GlassStamp>) -> Self {
        Self { reading: Mutex::new(None), glass }
    }

    pub fn glass(&self) -> &GlassStamp {
        &self.glass
    }

    /// Replace the message whole. An uneven column set is refused.
    pub fn publish(&self, reading: Reading) -> bool {
        if !reading.coherent() {
            return false;
        }
        *self.reading.lock().expect("screen text poisoned") = Some(reading);
        true
    }

    pub fn clear(&self) {
        *self.reading.lock().expect("screen text poisoned") = None;
    }

    pub fn snapshot(&self, now: Instant) -> Option<Reading> {
        let guard = self.reading.lock().expect("screen text poisoned");
        let reading = guard.as_ref()?;
        if now.saturating_duration_since(reading.at) > MAX_AGE {
            return None;
        }
        Some(reading.clone())
    }

    pub fn snapshot_json(&self, now: Instant) -> Value {
        let engine_now = self.glass.frame.load(Ordering::Relaxed);
        let Some(reading) = self.snapshot(now) else {
            return json!({
                "fresh": false,
                "seq": 0,
                "engineFrame": 0,
                "engineFrameNow": engine_now,
                "ageMs": null,
                "workedMs": null,
                "width": 0,
                "height": 0,
                "text": [],
                "x": [],
                "y": [],
                "w": [],
                "h": [],
                "conf": [],
            });
        };
        json!({
            "fresh": true,
            "seq": reading.seq,
            "engineFrame": reading.engine_frame,
            "engineFrameNow": engine_now,
            "ageMs": now.saturating_duration_since(reading.at).as_millis() as u64,
            "workedMs": reading.worked.as_millis() as u64,
            "width": reading.width,
            "height": reading.height,
            "text": reading.text,
            "x": reading.x,
            "y": reading.y,
            "w": reading.w,
            "h": reading.h,
            "conf": reading.conf,
        })
    }
}

/// Paint the disc flat so the body is not read as words. A side under 8, or a
/// rect that misses the frame, leaves the pixels alone.
pub fn blank_disc(rgba: &mut [u8], width: u32, height: u32, x: i32, y: i32, side: i32) {
    if side < 8 || width == 0 || height == 0 {
        return;
    }
    let x0 = x.max(0) as u32;
    let y0 = y.max(0) as u32;
    let x1 = ((x.saturating_add(side)).max(0) as u32).min(width);
    let y1 = ((y.saturating_add(side)).max(0) as u32).min(height);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    for row in y0..y1 {
        for col in x0..x1 {
            let i = ((row * width + col) * 4) as usize;
            if i + 3 >= rgba.len() {
                return;
            }
            rgba[i] = 128;
            rgba[i + 1] = 128;
            rgba[i + 2] = 128;
            rgba[i + 3] = 255;
        }
    }
}

/// Tesseract TSV, tab-split, level 5. The word is every field from column 12 on,
/// so a quote inside a token stays one word.
pub fn parse_tsv(tsv: &str) -> (Vec<String>, Vec<i32>, Vec<i32>, Vec<i32>, Vec<i32>, Vec<f32>) {
    let mut text = Vec::new();
    let mut x = Vec::new();
    let mut y = Vec::new();
    let mut w = Vec::new();
    let mut h = Vec::new();
    let mut conf = Vec::new();
    for raw in tsv.split(['\n', '\r']) {
        if raw.is_empty() || raw.starts_with("level\t") {
            continue;
        }
        let cell: Vec<&str> = raw.split('\t').collect();
        if cell.len() < 12 || cell[0] != "5" {
            continue;
        }
        let word = cell[11..].join("\t").trim().to_string();
        if word.is_empty() || word.chars().count() > 40 || word.contains('\n') {
            continue;
        }
        let (Some(xi), Some(yi), Some(wi), Some(hi)) = (
            cell[6].parse::<i32>().ok(),
            cell[7].parse::<i32>().ok(),
            cell[8].parse::<i32>().ok(),
            cell[9].parse::<i32>().ok(),
        ) else {
            continue;
        };
        if wi <= 0 || hi <= 0 {
            continue;
        }
        let c = cell[10].parse::<f32>().unwrap_or(-1.0);
        text.push(word);
        x.push(xi);
        y.push(yi);
        w.push(wi);
        h.push(hi);
        conf.push(c);
    }
    (text, x, y, w, h, conf)
}

fn write_ppm(path: &std::path::Path, width: u32, height: u32, rgba: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut file = std::fs::File::create(path)?;
    write!(file, "P6\n{width} {height}\n255\n")?;
    let mut rgb = Vec::with_capacity((width as usize) * (height as usize) * 3);
    for px in rgba.chunks_exact(4) {
        rgb.push(px[0]);
        rgb.push(px[1]);
        rgb.push(px[2]);
    }
    file.write_all(&rgb)
}

/// Words from one capture. `spawn` adds the bookkeeping around a published reading.
struct WordColumns {
    text: Vec<String>,
    x: Vec<i32>,
    y: Vec<i32>,
    w: Vec<i32>,
    h: Vec<i32>,
    conf: Vec<f32>,
}

enum ReadError {
    /// The shim was still busy at its deadline. The reader is retired.
    Deadline,
    Failed(String),
}

trait ScreenReader: Send {
    fn read(&mut self, frame: &IngressFrame) -> Result<WordColumns, ReadError>;
}

struct TesseractReader {
    dir: PathBuf,
}

impl ScreenReader for TesseractReader {
    fn read(&mut self, frame: &IngressFrame) -> Result<WordColumns, ReadError> {
        ocr_frame(frame, &self.dir).map_err(ReadError::Failed)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReaderChoice {
    Tesseract,
    Trt,
}

/// `None`, `""`, `"tesseract"`, `"vpi"`, and any other string are Tesseract.
/// `"trt"` names the engine. The value is the variable's text, not the process environment.
fn reader_choice(value: Option<&str>) -> ReaderChoice {
    match value {
        Some("trt") => ReaderChoice::Trt,
        _ => ReaderChoice::Tesseract,
    }
}

/// Unset, empty, `"tesseract"`, and `"trt"` are quiet. `"vpi"` is the rescale note.
/// Any other string is one line. The TensorRT arm logs its own fallback.
fn reader_notice(value: Option<&str>) -> Option<String> {
    match value {
        None | Some("") | Some("tesseract") | Some("trt") => None,
        Some("vpi") => Some("[screen-text] vpi rescales a frame; the reader stays tesseract".to_string()),
        Some(other) => Some(format!("[screen-text] PRESENCE_SCREEN_TEXT={other}; the reader stays tesseract")),
    }
}

/// Daemon-side caps. The shim writes at most this many detections and ids.
const TRT_MAX_N: u32 = 256;
const TRT_MAX_L: u32 = 40;
const TRT_DEADLINE_LINE: &str = "[screen-text] tensorrt missed the deadline; using tesseract";

fn trt_fallback_line(reason: &str) -> String {
    format!("[screen-text] tensorrt reader is not available ({reason}); using tesseract")
}

fn trt_engine_line(path: &str, net_w: u32, net_h: u32) -> String {
    format!("[screen-text] tensorrt engine {path} {net_w}x{net_h}")
}

/// `PRESENCE_TRT_CTC=1` is the only value that collapses. Anything else is already decoded.
fn ctc_enabled(value: Option<&str>) -> bool {
    matches!(value, Some("1"))
}

fn nonempty(value: Option<&str>) -> Option<&str> {
    match value {
        Some(text) if !text.is_empty() => Some(text),
        _ => None,
    }
}

/// Default soname when `PRESENCE_TRT_LIB` is unset or empty.
fn trt_lib_path(value: Option<&str>) -> &str {
    nonempty(value).unwrap_or("libpresence_trt.so")
}

struct TrtSpec {
    engine: Option<String>,
    alphabet_path: Option<String>,
    lib: Option<String>,
    ctc: bool,
}

impl TrtSpec {
    fn from_values(engine: Option<&str>, alphabet: Option<&str>, lib: Option<&str>, ctc: Option<&str>) -> Self {
        fn owned(value: Option<&str>) -> Option<String> {
            nonempty(value).map(str::to_string)
        }
        Self {
            engine: owned(engine),
            alphabet_path: owned(alphabet),
            lib: owned(lib),
            ctc: ctc_enabled(ctc),
        }
    }

    fn from_env() -> Self {
        let engine = std::env::var("PRESENCE_TRT_ENGINE").ok();
        let alphabet = std::env::var("PRESENCE_TRT_ALPHABET").ok();
        let lib = std::env::var("PRESENCE_TRT_LIB").ok();
        let ctc = std::env::var("PRESENCE_TRT_CTC").ok();
        Self::from_values(engine.as_deref(), alphabet.as_deref(), lib.as_deref(), ctc.as_deref())
    }
}

/// One network page. Boxes are network pixels, top-left, `x, y, w, h`.
struct SpotterPage {
    frame_w: u32,
    frame_h: u32,
    net_w: u32,
    net_h: u32,
    boxes: Vec<[f32; 4]>,
    scores: Vec<f32>,
    label_ids: Vec<Vec<i32>>,
}

fn scale_edge(value: f32, frame: u32, net: u32) -> i32 {
    if net == 0 || !value.is_finite() {
        return 0;
    }
    let scaled = value * (frame as f32) / (net as f32);
    if !scaled.is_finite() {
        return 0;
    }
    scaled.round() as i32
}

fn confidence_of(score: f32) -> f32 {
    if (0.0..=1.0).contains(&score) {
        score * 100.0
    } else {
        -1.0
    }
}

/// CTC drops the blank and collapses a run. Otherwise id `0` is only padding.
fn ids_for_lookup(ids: &[i32], ctc: bool) -> Vec<i32> {
    if !ctc {
        return ids.iter().copied().filter(|id| *id != 0).collect();
    }
    let mut out = Vec::with_capacity(ids.len());
    let mut prev: Option<i32> = None;
    for &id in ids {
        if prev == Some(id) {
            continue;
        }
        prev = Some(id);
        if id != 0 {
            out.push(id);
        }
    }
    out
}

fn word_from_ids(ids: &[i32], alphabet: &[String], ctc: bool) -> Option<String> {
    let mut word = String::new();
    for id in ids_for_lookup(ids, ctc) {
        if id == 0 {
            continue;
        }
        if id < 0 {
            return None;
        }
        let idx = (id as usize) - 1;
        if idx >= alphabet.len() {
            return None;
        }
        word.push_str(&alphabet[idx]);
    }
    if word.is_empty() || word.chars().count() > 40 || word.contains('\n') {
        return None;
    }
    Some(word)
}

/// `ctc` is `PRESENCE_TRT_CTC=1`. The collapse stays here, not in the shim.
fn words_from_spotter(page: &SpotterPage, alphabet: &[String], ctc: bool) -> WordColumns {
    let mut text = Vec::new();
    let mut x = Vec::new();
    let mut y = Vec::new();
    let mut w = Vec::new();
    let mut h = Vec::new();
    let mut conf = Vec::new();
    let n = page.boxes.len().min(page.scores.len()).min(page.label_ids.len());
    for i in 0..n {
        let box_xywh = page.boxes[i];
        let xi = scale_edge(box_xywh[0], page.frame_w, page.net_w);
        let yi = scale_edge(box_xywh[1], page.frame_h, page.net_h);
        let wi = scale_edge(box_xywh[2], page.frame_w, page.net_w);
        let hi = scale_edge(box_xywh[3], page.frame_h, page.net_h);
        if wi <= 0 || hi <= 0 {
            continue;
        }
        let Some(word) = word_from_ids(&page.label_ids[i], alphabet, ctc) else {
            continue;
        };
        text.push(word);
        x.push(xi);
        y.push(yi);
        w.push(wi);
        h.push(hi);
        conf.push(confidence_of(page.scores[i]));
    }
    WordColumns { text, x, y, w, h, conf }
}

fn load_alphabet(path: &Path) -> Result<Vec<String>, ()> {
    let text = std::fs::read_to_string(path).map_err(|_| ())?;
    Ok(text.lines().map(str::to_string).collect())
}

enum TrtFault {
    Deadline,
    Failed(String),
}

trait Spotter: Send {
    fn infer(&mut self, frame: &IngressFrame) -> Result<SpotterPage, TrtFault>;
}

type TrtOpenFn = unsafe extern "C" fn(*const c_char, *mut c_char, usize) -> i32;
type TrtInputFn = unsafe extern "C" fn(*mut u32, *mut u32) -> i32;
type TrtInferFn = unsafe extern "C" fn(
    *const u8,
    u32,
    u32,
    *mut f32,
    *mut f32,
    *mut i32,
    u32,
    u32,
    *mut u32,
    *mut u32,
) -> i32;
type TrtCloseFn = unsafe extern "C" fn();

struct DlopenSpotter {
    infer_fn: TrtInferFn,
    close_fn: TrtCloseFn,
    net_w: u32,
    net_h: u32,
    lib: libloading::Library,
}

impl DlopenSpotter {
    fn open(lib_path: &str, engine: &str) -> Result<Self, String> {
        let lib = unsafe { libloading::Library::new(lib_path) }.map_err(|_| "library is missing".to_string())?;
        let open_fn = load_sym::<TrtOpenFn>(&lib, b"trt_open\0")?;
        let input_fn = load_sym::<TrtInputFn>(&lib, b"trt_input_size\0")?;
        let infer_fn = load_sym::<TrtInferFn>(&lib, b"trt_infer\0")?;
        let close_fn = load_sym::<TrtCloseFn>(&lib, b"trt_close\0")?;
        let engine_c = CString::new(engine).map_err(|_| "engine: path".to_string())?;
        let mut err = [0u8; 512];
        let rc = unsafe { open_fn(engine_c.as_ptr(), err.as_mut_ptr().cast::<c_char>(), err.len()) };
        if rc != 0 {
            let detail = err_text(&err);
            let detail = if detail.is_empty() { "open failed".to_string() } else { detail };
            return Err(format!("engine: {detail}"));
        }
        let mut height = 0u32;
        let mut width = 0u32;
        let size_rc = unsafe { input_fn(&mut height, &mut width) };
        if size_rc != 0 || height == 0 || width == 0 {
            unsafe { close_fn() };
            return Err("engine: input size".to_string());
        }
        Ok(Self { infer_fn, close_fn, net_w: width, net_h: height, lib })
    }
}

impl Drop for DlopenSpotter {
    fn drop(&mut self) {
        unsafe { (self.close_fn)() };
        // Keep the library alive until `trt_close` has returned.
        let _loaded = &self.lib;
    }
}

impl Spotter for DlopenSpotter {
    fn infer(&mut self, frame: &IngressFrame) -> Result<SpotterPage, TrtFault> {
        let need = (frame.width as usize).saturating_mul(frame.height as usize).saturating_mul(4);
        if frame.width == 0 || frame.height == 0 || frame.rgba.len() < need {
            return Err(TrtFault::Failed("empty frame".to_string()));
        }
        let mut boxes = vec![0f32; (TRT_MAX_N * 4) as usize];
        let mut scores = vec![0f32; TRT_MAX_N as usize];
        let mut labels = vec![0i32; (TRT_MAX_N * TRT_MAX_L) as usize];
        let mut n = 0u32;
        let mut l = 0u32;
        let rc = unsafe {
            (self.infer_fn)(
                frame.rgba.as_ptr(),
                frame.width,
                frame.height,
                boxes.as_mut_ptr(),
                scores.as_mut_ptr(),
                labels.as_mut_ptr(),
                TRT_MAX_N,
                TRT_MAX_L,
                &mut n,
                &mut l,
            )
        };
        if rc == 1 {
            return Err(TrtFault::Deadline);
        }
        if rc != 0 {
            return Err(TrtFault::Failed(format!("tensorrt infer failed ({rc})")));
        }
        let n = (n.min(TRT_MAX_N)) as usize;
        let l = (l.min(TRT_MAX_L)) as usize;
        let mut page_boxes = Vec::with_capacity(n);
        let mut page_scores = Vec::with_capacity(n);
        let mut page_ids = Vec::with_capacity(n);
        for i in 0..n {
            let b = i * 4;
            page_boxes.push([boxes[b], boxes[b + 1], boxes[b + 2], boxes[b + 3]]);
            page_scores.push(scores[i]);
            let row = i * TRT_MAX_L as usize;
            page_ids.push(labels[row..row + l].to_vec());
        }
        Ok(SpotterPage {
            frame_w: frame.width,
            frame_h: frame.height,
            net_w: self.net_w,
            net_h: self.net_h,
            boxes: page_boxes,
            scores: page_scores,
            label_ids: page_ids,
        })
    }
}

fn load_sym<T: Copy>(lib: &libloading::Library, name: &[u8]) -> Result<T, String> {
    unsafe { lib.get::<T>(name).map(|sym| *sym).map_err(|_| "binding is missing".to_string()) }
}

fn err_text(buf: &[u8]) -> String {
    let end = buf.iter().position(|byte| *byte == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).trim().to_string()
}

struct TrtReader {
    spotter: Box<dyn Spotter>,
    alphabet: Vec<String>,
    ctc: bool,
    retired: bool,
    net_w: u32,
    net_h: u32,
}

impl TrtReader {
    fn net_size(&self) -> (u32, u32) {
        (self.net_w, self.net_h)
    }
}

impl ScreenReader for TrtReader {
    fn read(&mut self, frame: &IngressFrame) -> Result<WordColumns, ReadError> {
        if self.retired {
            return Err(ReadError::Deadline);
        }
        match self.spotter.infer(frame) {
            Ok(page) => Ok(words_from_spotter(&page, &self.alphabet, self.ctc)),
            Err(TrtFault::Deadline) => {
                self.retired = true;
                Err(ReadError::Deadline)
            }
            Err(TrtFault::Failed(message)) => Err(ReadError::Failed(message)),
        }
    }
}

fn open_trt_reader(spec: &TrtSpec) -> Result<TrtReader, String> {
    let engine = spec.engine.as_deref().ok_or("PRESENCE_TRT_ENGINE is unset")?;
    let alphabet_path = spec.alphabet_path.as_deref().ok_or("alphabet is missing")?;
    let alphabet = load_alphabet(Path::new(alphabet_path)).map_err(|_| "alphabet is missing".to_string())?;
    let lib = trt_lib_path(spec.lib.as_deref());
    let spotter = DlopenSpotter::open(lib, engine)?;
    let (net_w, net_h) = (spotter.net_w, spotter.net_h);
    Ok(TrtReader {
        spotter: Box::new(spotter),
        alphabet,
        ctc: spec.ctc,
        retired: false,
        net_w,
        net_h,
    })
}

enum Reader {
    Tesseract(TesseractReader),
    Trt(TrtReader),
}

impl Reader {
    fn read(&mut self, frame: &IngressFrame) -> Result<WordColumns, ReadError> {
        match self {
            Reader::Tesseract(reader) => reader.read(frame),
            Reader::Trt(reader) => reader.read(frame),
        }
    }

    fn retire_to_tesseract(&mut self, dir: PathBuf) {
        *self = Reader::Tesseract(TesseractReader { dir });
    }
}

/// `ppm`, `base`, then the page-mode TSV arguments. No `--dpi`.
fn tesseract_args(ppm: &std::path::Path, base: &std::path::Path) -> Vec<String> {
    let mut args = vec![ppm.display().to_string(), base.display().to_string()];
    args.extend(["--psm", "3", "tsv"].map(str::to_string));
    args
}

fn ocr_frame(frame: &IngressFrame, dir: &std::path::Path) -> Result<WordColumns, String> {
    let ppm = dir.join("frame.ppm");
    let base = dir.join("frame");
    write_ppm(&ppm, frame.width, frame.height, &frame.rgba).map_err(|e| format!("ppm: {e}"))?;
    // The whole output is a page. A crop of a box stays on the block mode.
    let output = Command::new("tesseract")
        .args(tesseract_args(&ppm, &base))
        .output()
        .map_err(|e| format!("tesseract: {e}"))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!("tesseract exited {}: {err}", output.status));
    }
    let tsv_path = PathBuf::from(format!("{}.tsv", base.display()));
    let tsv = std::fs::read_to_string(&tsv_path).map_err(|e| format!("tsv: {e}"))?;
    let (text, x, y, w, h, conf) = parse_tsv(&tsv);
    Ok(WordColumns { text, x, y, w, h, conf })
}

/// Lazy worker. One copy, one recognizer pass, one posted message. The thread
/// owns its Wayland connection and drops it while the session is hidden.
pub fn spawn(memory: Arc<TextMemory>, enabled: Arc<AtomicBool>) {
    let _ = thread::Builder::new().name("screen-text".into()).spawn(move || {
        let dir = std::env::temp_dir().join("presence-screen-text");
        let _ = std::fs::create_dir_all(&dir);
        let raw = std::env::var("PRESENCE_SCREEN_TEXT").ok();
        if let Some(line) = reader_notice(raw.as_deref()) {
            eprintln!("{line}");
        }
        let mut reader = Reader::Tesseract(TesseractReader { dir: dir.clone() });
        let mut trt_pending = reader_choice(raw.as_deref()) == ReaderChoice::Trt;
        let mut logged_deadline = false;
        let mut src: Option<WlrScreenSource> = None;
        let mut seq = 0u64;
        loop {
            if !enabled.load(Ordering::Relaxed) {
                memory.clear();
                src = None;
                thread::sleep(Duration::from_millis(200));
                continue;
            }
            // Open once, and only while capture is enabled, before the first frame.
            if trt_pending {
                let spec = TrtSpec::from_env();
                let engine_path = spec.engine.clone().unwrap_or_default();
                match open_trt_reader(&spec) {
                    Ok(opened) => {
                        let (net_w, net_h) = opened.net_size();
                        eprintln!("{}", trt_engine_line(&engine_path, net_w, net_h));
                        reader = Reader::Trt(opened);
                    }
                    Err(reason) => {
                        eprintln!("{}", trt_fallback_line(&reason));
                        reader = Reader::Tesseract(TesseractReader { dir: dir.clone() });
                    }
                }
                trt_pending = false;
            }
            if src.is_none() {
                match WlrScreenSource::connect() {
                    Ok(next) => src = Some(next),
                    Err(error) => {
                        eprintln!("[screen-text] {error}");
                        thread::sleep(Duration::from_secs(1));
                        continue;
                    }
                }
            }
            let started = Instant::now();
            let engine_frame = memory.glass().frame.load(Ordering::Relaxed);
            let captured = src.as_mut().unwrap().next_frame();
            let frame = match captured {
                Ok(Some(mut frame)) => {
                    let glass = memory.glass();
                    blank_disc(
                        &mut frame.rgba,
                        frame.width,
                        frame.height,
                        glass.disc_x.load(Ordering::Relaxed),
                        glass.disc_y.load(Ordering::Relaxed),
                        glass.disc_side.load(Ordering::Relaxed),
                    );
                    frame
                }
                Ok(None) => {
                    eprintln!("[screen-text] capture returned no frame");
                    thread::sleep(Duration::from_millis(400));
                    continue;
                }
                Err(error) => {
                    eprintln!("[screen-text] {error}");
                    src = None;
                    thread::sleep(Duration::from_millis(400));
                    continue;
                }
            };
            match reader.read(&frame) {
                Ok(columns) => {
                    seq += 1;
                    let reading = Reading {
                        seq,
                        engine_frame,
                        at: Instant::now(),
                        worked: started.elapsed(),
                        width: frame.width,
                        height: frame.height,
                        text: columns.text,
                        x: columns.x,
                        y: columns.y,
                        w: columns.w,
                        h: columns.h,
                        conf: columns.conf,
                    };
                    let n = reading.text.len();
                    let ms = reading.worked.as_millis();
                    if memory.publish(reading) {
                        eprintln!("[screen-text] {n} words in {ms}ms (engine frame {engine_frame})");
                    }
                }
                Err(ReadError::Deadline) => {
                    if !logged_deadline {
                        eprintln!("{TRT_DEADLINE_LINE}");
                        logged_deadline = true;
                    }
                    reader.retire_to_tesseract(dir.clone());
                    thread::sleep(Duration::from_millis(400));
                }
                Err(ReadError::Failed(error)) => {
                    eprintln!("[screen-text] {error}");
                    thread::sleep(Duration::from_millis(400));
                }
            }
            let spent = started.elapsed();
            if spent < MIN_GAP {
                thread::sleep(MIN_GAP - spent);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quoted_token_stays_one_word() {
        let tsv = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n5\t1\t1\t1\t1\t1\t10\t20\t30\t11\t88.5\t\"John\n";
        let (text, x, y, w, h, conf) = parse_tsv(tsv);
        assert_eq!(text, vec!["\"John".to_string()]);
        assert_eq!((x[0], y[0], w[0], h[0]), (10, 20, 30, 11));
        assert!((conf[0] - 88.5).abs() < 0.01);
    }

    #[test]
    fn an_uneven_message_is_refused_and_a_stale_one_is_hidden() {
        let glass = Arc::new(GlassStamp::new());
        let memory = TextMemory::new(glass);
        let bad = Reading {
            seq: 1,
            engine_frame: 1,
            at: Instant::now(),
            worked: Duration::from_millis(10),
            width: 10,
            height: 10,
            text: vec!["a".into()],
            x: vec![1],
            y: vec![1],
            w: vec![1],
            h: vec![],
            conf: vec![1.0],
        };
        assert!(!memory.publish(bad));
        assert!(memory.snapshot(Instant::now()).is_none());

        let old = Reading {
            seq: 2,
            engine_frame: 3,
            at: Instant::now() - Duration::from_secs(30),
            worked: Duration::from_millis(20),
            width: 8,
            height: 8,
            text: vec!["kept".into()],
            x: vec![1],
            y: vec![2],
            w: vec![3],
            h: vec![4],
            conf: vec![90.0],
        };
        assert!(memory.publish(old));
        assert!(memory.snapshot(Instant::now()).is_none());

        let fresh = Reading {
            seq: 3,
            engine_frame: 4,
            at: Instant::now(),
            worked: Duration::from_millis(20),
            width: 8,
            height: 8,
            text: vec!["kept".into()],
            x: vec![1],
            y: vec![2],
            w: vec![3],
            h: vec![4],
            conf: vec![90.0],
        };
        assert!(memory.publish(fresh));
        let got = memory.snapshot(Instant::now()).unwrap();
        assert_eq!(got.text, vec!["kept".to_string()]);
        assert!(got.coherent());
    }

    #[test]
    fn the_disc_is_grey_and_the_rest_of_the_frame_is_not() {
        let mut rgba = vec![0u8; 16 * 16 * 4];
        // Under eight pixels is not a body, so the copy stays as it was.
        blank_disc(&mut rgba, 16, 16, 2, 3, 4);
        let i = (3 * 16 + 2) * 4;
        assert_eq!(&rgba[i..i + 4], &[0, 0, 0, 0]);

        blank_disc(&mut rgba, 16, 16, 2, 3, 8);
        assert_eq!(&rgba[0..4], &[0, 0, 0, 0]);
        assert_eq!(&rgba[i..i + 4], &[128, 128, 128, 255]);
        let outside = (3 * 16 + 10) * 4;
        assert_eq!(&rgba[outside..outside + 4], &[0, 0, 0, 0]);

        blank_disc(&mut rgba, 16, 16, 0, 0, 0);
        assert_eq!(&rgba[0..4], &[0, 0, 0, 0]);
        assert_eq!(&rgba[i..i + 4], &[128, 128, 128, 255]);
    }

    #[test]
    fn gj0_1_reader_choice() {
        assert_eq!(reader_choice(None), ReaderChoice::Tesseract);
        assert_eq!(reader_choice(Some("")), ReaderChoice::Tesseract);
        assert_eq!(reader_choice(Some("tesseract")), ReaderChoice::Tesseract);
        assert_eq!(reader_choice(Some("trt")), ReaderChoice::Trt);
        assert_eq!(reader_choice(Some("vpi")), ReaderChoice::Tesseract);
        assert_eq!(reader_choice(Some("argus")), ReaderChoice::Tesseract);
        assert_eq!(reader_choice(Some("other")), ReaderChoice::Tesseract);

        assert_eq!(reader_notice(None), None);
        assert_eq!(reader_notice(Some("")), None);
        assert_eq!(reader_notice(Some("tesseract")), None);
        assert_eq!(reader_notice(Some("trt")), None);
        assert_eq!(
            reader_notice(Some("vpi")).as_deref(),
            Some("[screen-text] vpi rescales a frame; the reader stays tesseract")
        );
        assert_eq!(
            reader_notice(Some("other")).as_deref(),
            Some("[screen-text] PRESENCE_SCREEN_TEXT=other; the reader stays tesseract")
        );
    }

    #[test]
    fn gj0_2_tesseract_args_are_psm_3_tsv() {
        let args = tesseract_args(std::path::Path::new("frame.ppm"), std::path::Path::new("frame"));
        assert_eq!(args, ["frame.ppm", "frame", "--psm", "3", "tsv"].map(str::to_string).to_vec());
        assert!(args.iter().all(|arg| !arg.contains("--dpi")));
    }

    fn page(frame_w: u32, frame_h: u32, net_w: u32, net_h: u32, boxes: Vec<[f32; 4]>, scores: Vec<f32>, label_ids: Vec<Vec<i32>>) -> SpotterPage {
        SpotterPage { frame_w, frame_h, net_w, net_h, boxes, scores, label_ids }
    }

    #[test]
    fn gj3_1_half_scale_box_confidence_and_drops() {
        let alphabet = vec!["a".to_string()];
        let forty = vec![1; 40];
        let forty_one = vec![1; 41];
        let spot = page(
            200,
            100,
            100,
            50,
            vec![
                [10.0, 20.0, 30.0, 8.0],
                [1.0, 1.0, 4.0, 4.0],
                [1.0, 1.0, 4.0, 4.0],
                [1.0, 1.0, 0.0, 4.0],
                [1.0, 1.0, 4.0, 4.0],
                [1.0, 1.0, 4.0, 4.0],
                [1.0, 1.0, 4.0, 4.0],
                [1.0, 1.0, 4.0, 4.0],
            ],
            vec![0.87, 0.5, 0.5, 0.5, 0.5, -0.2, 1.0, 0.0],
            vec![
                vec![1, 0, 1],
                forty_one,
                vec![0, 0],
                vec![1],
                vec![2],
                vec![1],
                forty,
                vec![1],
            ],
        );
        let cols = words_from_spotter(&spot, &alphabet, false);
        assert_eq!(cols.text.len(), cols.x.len());
        assert_eq!(cols.text.len(), cols.conf.len());
        assert_eq!(
            cols.text,
            vec!["aa".to_string(), "a".to_string(), "a".repeat(40), "a".to_string()]
        );
        assert_eq!((cols.x[0], cols.y[0], cols.w[0], cols.h[0]), (20, 40, 60, 16));
        assert!((cols.conf[0] - 87.0).abs() < 1e-3, "{}", cols.conf[0]);
        assert_eq!(cols.conf[1], -1.0);
        assert_eq!(cols.conf[2], 100.0);
        assert_eq!(cols.conf[3], 0.0);
        assert!(cols.text.iter().all(|word| word.chars().count() <= 40));
    }

    #[test]
    fn gj3_2_ctc_collapses_repeats_and_the_blank() {
        // The ticket's fixture alphabet is `h e l o`: id 8 is h, id 3 is l,
        // and the neighbours the collapse does not emit are e and o.
        let mut alphabet = vec![String::new(); 8];
        alphabet[1] = "e".into();
        alphabet[2] = "l".into();
        alphabet[3] = "o".into();
        alphabet[7] = "h".into();
        assert_eq!(ids_for_lookup(&[8, 8, 0, 3], true), vec![8, 3]);
        assert_eq!(ids_for_lookup(&[8, 0, 8], true), vec![8, 8]);
        let spot = page(20, 10, 20, 10, vec![[1.0, 1.0, 4.0, 2.0]], vec![1.0], vec![vec![8, 8, 0, 3]]);
        let cols = words_from_spotter(&spot, &alphabet, true);
        assert_eq!(cols.text, vec!["hl".to_string()]);
        let raw = words_from_spotter(&spot, &alphabet, false);
        assert_eq!(raw.text, vec!["hhl".to_string()]);
        assert!(!ctc_enabled(None));
        assert!(!ctc_enabled(Some("")));
        assert!(!ctc_enabled(Some("0")));
        assert!(!ctc_enabled(Some("true")));
        assert!(ctc_enabled(Some("1")));
    }

    #[test]
    fn gj3_3_an_uneven_mapper_result_is_refused() {
        let alphabet = vec!["a".to_string()];
        let spot = page(10, 10, 10, 10, vec![[1.0, 2.0, 3.0, 4.0]], vec![0.5], vec![vec![1]]);
        let cols = words_from_spotter(&spot, &alphabet, false);
        assert_eq!(cols.text.len(), cols.x.len());
        assert_eq!(cols.x.len(), cols.y.len());
        assert_eq!(cols.y.len(), cols.w.len());
        assert_eq!(cols.w.len(), cols.h.len());
        assert_eq!(cols.h.len(), cols.conf.len());
        let glass = Arc::new(GlassStamp::new());
        let memory = TextMemory::new(glass);
        let reading = Reading {
            seq: 1,
            engine_frame: 1,
            at: Instant::now(),
            worked: Duration::from_millis(10),
            width: spot.frame_w,
            height: spot.frame_h,
            text: cols.text.clone(),
            x: cols.x.clone(),
            y: cols.y.clone(),
            w: cols.w.clone(),
            h: cols.h.clone(),
            conf: cols.conf.clone(),
        };
        assert!(memory.publish(reading));
        let uneven = Reading {
            seq: 2,
            engine_frame: 1,
            at: Instant::now(),
            worked: Duration::from_millis(10),
            width: spot.frame_w,
            height: spot.frame_h,
            text: cols.text,
            x: cols.x,
            y: cols.y,
            w: cols.w,
            h: cols.h,
            conf: Vec::new(),
        };
        assert!(!memory.publish(uneven));
    }

    struct TempPaths(Vec<PathBuf>);

    impl Drop for TempPaths {
        fn drop(&mut self) {
            for path in &self.0 {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    fn unique_stem(tag: &str) -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        std::env::temp_dir().join(format!("presence-trt-{tag}-{}-{}-{n}", std::process::id(), nanos))
    }

    fn compile_so(source: &str, tag: &str, keep: &mut TempPaths) -> PathBuf {
        let stem = unique_stem(tag);
        let src = stem.with_extension("c");
        let so = stem.with_extension("so");
        std::fs::write(&src, source).unwrap();
        let out = Command::new("cc")
            .args(["-shared", "-fPIC", "-std=c11", "-Wall", "-Werror", "-o"])
            .arg(&so)
            .arg(&src)
            .output()
            .expect("cc");
        let _ = std::fs::remove_file(&src);
        assert!(out.status.success(), "cc failed: {}", String::from_utf8_lossy(&out.stderr));
        keep.0.push(so.clone());
        so
    }

    fn alphabet_file(text: &str, keep: &mut TempPaths) -> PathBuf {
        let path = unique_stem("alphabet").with_extension("txt");
        std::fs::write(&path, text).unwrap();
        keep.0.push(path.clone());
        path
    }

    fn engine_file(suffix: &str, keep: &mut TempPaths) -> PathBuf {
        let path = unique_stem("engine").with_extension(suffix);
        std::fs::write(&path, b"engine").unwrap();
        keep.0.push(path.clone());
        keep.0.push(PathBuf::from(format!("{}.calls", path.display())));
        keep.0.push(PathBuf::from(format!("{}.closed", path.display())));
        path
    }

    fn call_count(engine: &Path) -> u32 {
        let path = format!("{}.calls", engine.display());
        std::fs::read_to_string(path).ok().and_then(|text| text.trim().parse().ok()).unwrap_or(0)
    }

    fn frame(width: u32, height: u32) -> IngressFrame {
        IngressFrame { width, height, rgba: vec![0u8; (width * height * 4) as usize] }
    }

    const STUB_SO: &str = r#"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static char g_engine[512];
static int g_calls;

static void write_calls(void) {
    char path[600];
    snprintf(path, sizeof path, "%s.calls", g_engine);
    FILE *file = fopen(path, "w");
    if (!file) {
        return;
    }
    fprintf(file, "%d\n", g_calls);
    fclose(file);
}

int trt_open(const char *engine, char *err, size_t err_len) {
    g_calls = 0;
    g_engine[0] = 0;
    if (!engine) {
        return -1;
    }
    snprintf(g_engine, sizeof g_engine, "%s", engine);
    if (strstr(engine, ".fail") != 0) {
        if (err && err_len > 0) {
            snprintf(err, err_len, "deserialize failed");
        }
        return -1;
    }
    if (err && err_len > 0) {
        err[0] = 0;
    }
    return 0;
}

int trt_input_size(uint32_t *h, uint32_t *w) {
    if (strstr(g_engine, ".nosize") != 0) {
        return -1;
    }
    if (h) {
        *h = 8;
    }
    if (w) {
        *w = 16;
    }
    return 0;
}

int trt_infer(const uint8_t *rgba, uint32_t frame_w, uint32_t frame_h, float *boxes, float *scores,
              int32_t *label_ids, uint32_t max_n, uint32_t max_l, uint32_t *n, uint32_t *l) {
    (void)rgba;
    (void)frame_w;
    (void)frame_h;
    g_calls += 1;
    write_calls();
    if (strstr(g_engine, ".down") != 0) {
        return -3;
    }
    if (strstr(g_engine, ".deadline") != 0) {
        return 1;
    }
    if (!boxes || !scores || !label_ids || !n || !l || max_n < 2 || max_l < 2) {
        return -1;
    }
    boxes[0] = 1.f;
    boxes[1] = 2.f;
    boxes[2] = 3.f;
    boxes[3] = 4.f;
    boxes[4] = 2.f;
    boxes[5] = 2.f;
    boxes[6] = 2.f;
    boxes[7] = 2.f;
    scores[0] = 0.5f;
    scores[1] = 1.f;
    label_ids[0 * max_l + 0] = 1;
    label_ids[0 * max_l + 1] = 0;
    label_ids[1 * max_l + 0] = 1;
    label_ids[1 * max_l + 1] = 1;
    *n = 2;
    *l = 2;
    return 0;
}

void trt_close(void) {
    if (g_engine[0] == 0) {
        return;
    }
    char path[600];
    snprintf(path, sizeof path, "%s.closed", g_engine);
    FILE *file = fopen(path, "w");
    if (!file) {
        return;
    }
    fputs("1\n", file);
    fclose(file);
}
"#;

    fn opened(so: &Path, engine: &Path, alphabet: &Path, ctc: bool) -> Result<TrtReader, String> {
        let spec = TrtSpec::from_values(
            Some(&engine.display().to_string()),
            Some(&alphabet.display().to_string()),
            Some(&so.display().to_string()),
            if ctc { Some("1") } else { None },
        );
        open_trt_reader(&spec)
    }

    fn must_open(so: &Path, engine: &Path, alphabet: &Path) -> TrtReader {
        match opened(so, engine, alphabet, false) {
            Ok(reader) => reader,
            Err(message) => panic!("{message}"),
        }
    }

    fn must_fail(result: Result<TrtReader, String>) -> String {
        match result {
            Err(message) => message,
            Ok(_) => panic!("opened"),
        }
    }

    #[test]
    fn gj3_5_deadline_retires_the_reader() {
        let mut keep = TempPaths(Vec::new());
        let so = compile_so(STUB_SO, "stub", &mut keep);
        let alphabet = alphabet_file("h\n", &mut keep);
        let engine = engine_file("deadline", &mut keep);
        let mut reader = Reader::Trt(must_open(&so, &engine, &alphabet));
        let sample = frame(32, 16);
        assert!(matches!(reader.read(&sample), Err(ReadError::Deadline)));
        assert!(matches!(reader.read(&sample), Err(ReadError::Deadline)));
        assert_eq!(call_count(&engine), 1);
        assert!(matches!(reader, Reader::Trt(_)));
        reader.retire_to_tesseract(std::env::temp_dir());
        assert!(matches!(reader, Reader::Tesseract(_)));
        assert_eq!(call_count(&engine), 1);
        let closed = format!("{}.closed", engine.display());
        assert_eq!(std::fs::read_to_string(&closed).unwrap().trim(), "1");

        let down = engine_file("down", &mut keep);
        let mut still = Reader::Trt(must_open(&so, &down, &alphabet));
        match still.read(&sample) {
            Err(ReadError::Failed(message)) => assert!(message.contains("(-3)"), "{message}"),
            Err(ReadError::Deadline) => panic!("deadline"),
            Ok(_) => panic!("posted"),
        }
        match still.read(&sample) {
            Err(ReadError::Failed(_)) => {}
            Err(ReadError::Deadline) => panic!("deadline"),
            Ok(_) => panic!("posted"),
        }
        assert_eq!(call_count(&down), 2);
        assert!(matches!(still, Reader::Trt(_)));
        drop(still);

        let ok = engine_file("ok", &mut keep);
        let mut posting = Reader::Trt(must_open(&so, &ok, &alphabet));
        let columns = match posting.read(&sample) {
            Ok(columns) => columns,
            Err(ReadError::Failed(message)) => panic!("{message}"),
            Err(ReadError::Deadline) => panic!("deadline"),
        };
        assert_eq!(columns.text, vec!["h".to_string(), "hh".to_string()]);
        assert_eq!((columns.x[0], columns.y[0], columns.w[0], columns.h[0]), (2, 4, 6, 8));
        assert!((columns.conf[0] - 50.0).abs() < 1e-3);
        assert_eq!(columns.conf[1], 100.0);
        assert_eq!(columns.text.len(), columns.conf.len());
    }

    #[test]
    fn trt_missing_piece_uses_tesseract() {
        let mut keep = TempPaths(Vec::new());
        let unset = TrtSpec::from_values(None, None, None, None);
        assert_eq!(must_fail(open_trt_reader(&unset)), "PRESENCE_TRT_ENGINE is unset");
        let empty = TrtSpec::from_values(Some(""), Some("alpha"), None, None);
        assert_eq!(must_fail(open_trt_reader(&empty)), "PRESENCE_TRT_ENGINE is unset");
        let no_alphabet = TrtSpec::from_values(Some("engine.plan"), None, None, None);
        assert_eq!(must_fail(open_trt_reader(&no_alphabet)), "alphabet is missing");
        let missing_file = unique_stem("missing-alphabet").with_extension("txt");
        let unreadable = TrtSpec::from_values(Some("engine.plan"), Some(missing_file.to_str().unwrap()), None, None);
        assert_eq!(must_fail(open_trt_reader(&unreadable)), "alphabet is missing");

        let alphabet = alphabet_file("h\ne\nl\no\n", &mut keep);
        let loaded = load_alphabet(&alphabet).unwrap();
        assert_eq!(loaded, vec!["h".to_string(), "e".to_string(), "l".to_string(), "o".to_string()]);
        let named = page(8, 8, 8, 8, vec![[0.0, 0.0, 2.0, 2.0]], vec![0.25], vec![vec![1, 3]]);
        assert_eq!(words_from_spotter(&named, &loaded, false).text, vec!["hl".to_string()]);

        let absent = unique_stem("missing-lib").with_extension("so");
        let engine = engine_file("plan", &mut keep);
        let missing_lib = TrtSpec::from_values(
            Some(&engine.display().to_string()),
            Some(&alphabet.display().to_string()),
            Some(&absent.display().to_string()),
            None,
        );
        assert_eq!(must_fail(open_trt_reader(&missing_lib)), "library is missing");

        let placeholder = compile_so("int trt_placeholder(void) { return 0; }\n", "empty", &mut keep);
        let missing_binding = TrtSpec::from_values(
            Some(&engine.display().to_string()),
            Some(&alphabet.display().to_string()),
            Some(&placeholder.display().to_string()),
            None,
        );
        assert_eq!(must_fail(open_trt_reader(&missing_binding)), "binding is missing");

        let so = compile_so(STUB_SO, "stub", &mut keep);
        let failed = engine_file("fail", &mut keep);
        assert_eq!(must_fail(opened(&so, &failed, &alphabet, false)), "engine: deserialize failed");
        assert!(!Path::new(&format!("{}.closed", failed.display())).exists());

        let nosize = engine_file("nosize", &mut keep);
        assert_eq!(must_fail(opened(&so, &nosize, &alphabet, false)), "engine: input size");
        assert_eq!(std::fs::read_to_string(format!("{}.closed", nosize.display())).unwrap().trim(), "1");

        assert_eq!(trt_lib_path(None), "libpresence_trt.so");
        assert_eq!(trt_lib_path(Some("")), "libpresence_trt.so");
        assert_eq!(trt_lib_path(Some("/tmp/libpresence_trt.so")), "/tmp/libpresence_trt.so");
        assert_eq!(
            trt_fallback_line("PRESENCE_TRT_ENGINE is unset"),
            "[screen-text] tensorrt reader is not available (PRESENCE_TRT_ENGINE is unset); using tesseract"
        );
        assert_eq!(trt_engine_line("/opt/page.engine", 320, 48), "[screen-text] tensorrt engine /opt/page.engine 320x48");
        assert_eq!(TRT_DEADLINE_LINE, "[screen-text] tensorrt missed the deadline; using tesseract");
    }

    #[test]
    fn trt_shim_stays_off_the_daemon_link() {
        let src = include_str!("screen_text.rs");
        let prod = src.split("mod tests").next().unwrap();
        assert!(!prod.contains("libnvinfer"));
        assert!(!prod.contains("libcudart"));
        assert!(prod.contains("libpresence_trt.so"));
        assert!(prod.contains("const TRT_MAX_N: u32 = 256"));
        assert!(prod.contains("const TRT_MAX_L: u32 = 40"));
        assert!(!prod.contains("not built yet"));
        let spawn_at = prod.find("pub fn spawn").unwrap();
        let body = &prod[spawn_at..];
        let disabled_end = body.find("continue").unwrap();
        let disabled = &body[..disabled_end];
        assert!(!disabled.contains("open_trt_reader"));
        assert!(!disabled.contains("trt_infer"));
        let engine_at = body.find("trt_engine_line").unwrap();
        let words_at = body.find("words in").unwrap();
        assert!(engine_at < words_at);
        assert!(body.contains("at: Instant::now()"));
        assert!(body.contains("width: frame.width"));
        assert!(body.contains("height: frame.height"));
        let cargo = include_str!("../Cargo.toml");
        assert!(!cargo.contains("nvinfer"));
        assert!(!cargo.contains("libcudart"));
        assert!(!cargo.contains("presence-trt"));
        let build = include_str!("../build.rs");
        assert!(!build.contains("presence-trt"));
        assert!(!build.contains("nvinfer"));
        let pkg = include_str!("../../package.json");
        let line = pkg.lines().find(|line| line.contains("\"build:daemon\"")).unwrap();
        assert!(!line.contains("presence-trt"));
        assert!(!line.contains("--target"));
        let shim = include_str!("../../jetson/presence-trt/shim.cpp");
        assert!(shim.contains("cudaStreamCreateWithPriority"));
        assert!(shim.contains("cudaDeviceGetStreamPriorityRange"));
        assert!(shim.contains("cudaStreamQuery"));
        assert!(shim.contains("PRESENCE_TRT_DEADLINE_MS"));
        assert!(shim.contains("return 500"));
        assert!(shim.contains(", least)"));
        assert!(shim.contains("\"images\""));
        assert!(shim.contains("\"boxes\""));
        assert!(shim.contains("\"scores\""));
        assert!(shim.contains("\"label_ids\""));
        assert!(shim.contains("NvInfer.h"));
        assert!(shim.contains("cuda_runtime_api.h"));
        assert!(!shim.contains("setDLACore"));
    }
}
