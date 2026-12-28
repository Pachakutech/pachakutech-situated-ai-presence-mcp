//! Perceptual memory of the words on the glass.
//!
//! The capture clock stays 10 Hz. This actor is not on that clock. It takes
//! one reused shared-memory copy when it is free, runs Tesseract, and posts
//! one frame-coherent message: columns of equal length, every word from that
//! single copy. The overlay loop does not wait. A query reads the latest
//! complete message, and a message older than [`MAX_AGE`] is not offered.
//!
//! `PRESENCE_SCREEN_REGIONS=1` consults the published heat field. A clean
//! field keeps the posted reading and does not run Tesseract. A dirty field
//! whose signatures only moved within two cells holds the same way. Any other
//! value, including unset, reads the whole frame.

#[cfg(target_os = "linux")]
use crate::actors::ingress::screen_wlr::WlrScreenSource;
use crate::actors::ingress::{FrameSource, IngressFrame};
use crate::screen_heat::{region_read, reordered_field, CellField, CellFieldSlot, DirtyMap, PixelRect};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(target_os = "macos")]
use crate::actors::ingress::frame_slot::{FrameSlot, SlotSource};
use std::thread;
use std::time::{Duration, Instant};

/// How long a posted message may be offered. The pixels are older by `workedMs`.
pub const MAX_AGE: Duration = Duration::from_secs(8);
/// Do not start another copy sooner than the engine's capture interval.
const MIN_GAP: Duration = Duration::from_millis(100);
/// `sampled_ns` older than this is not a field to skip or crop from.
const FIELD_STALE_NS: u64 = 500_000_000;
/// A clean field still rereads the whole frame on this period. Crops do not reset it.
const FULL_READ_AFTER: Duration = Duration::from_secs(30);
/// At most one hold line per second.
const HOLD_LOG_AFTER: Duration = Duration::from_secs(1);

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

struct Held {
    words: usize,
    pixel_age_ms: u128,
    engine_frame: u64,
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

    fn has_reading(&self) -> bool {
        self.reading.lock().expect("screen text poisoned").is_some()
    }

    fn copy_reading(&self) -> Option<Reading> {
        self.reading.lock().expect("screen text poisoned").clone()
    }

    /// Refresh `at` and `worked` without a new `seq`. `captured_at` is the
    /// instant just before the copy that produced these words, and it does
    /// not move here.
    fn hold(&self, now: Instant, captured_at: Instant) -> Option<Held> {
        let mut guard = self.reading.lock().expect("screen text poisoned");
        let reading = guard.as_mut()?;
        reading.at = now;
        reading.worked = now.saturating_duration_since(captured_at);
        Some(Held {
            words: reading.text.len(),
            pixel_age_ms: reading.worked.as_millis(),
            engine_frame: reading.engine_frame,
        })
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

/// True only for the string `1`. Unset, empty, and every other value stay off.
fn regions_choice(value: Option<&str>) -> bool {
    value == Some("1")
}

#[derive(Default)]
struct SamplerClock {
    last_full: Option<Instant>,
    captured_at: Option<Instant>,
    size_noted: bool,
    last_hold_log: Option<Instant>,
}

enum Plan {
    Hold { age_ms: i64, frame_gap: i64 },
    /// Every dirty signature matched a different dirty cell within two cells.
    Reorder { fraction: f32, age_ms: i64, frame_gap: i64 },
    Whole { n: usize, fraction: f32, reason: &'static str, age_ms: i64, frame_gap: i64 },
    Crop { rects: Vec<PixelRect>, fraction: f32, screen_w: u32, screen_h: u32, age_ms: i64, frame_gap: i64 },
}

enum Step {
    Gap { started: Instant },
    Miss,
    Source(String),
    Ocr(String),
}

fn due_reason(posted: bool, last_full: Option<Instant>, now: Instant) -> Option<&'static str> {
    if !posted {
        return Some("due_unposted");
    }
    match last_full {
        None => Some("due_unstamped"),
        Some(at) if now.saturating_duration_since(at) >= FULL_READ_AFTER => Some("due_30s"),
        Some(_) => None,
    }
}

fn stale_reason(curr: &CellField, now_ns: u64, glass_frame: u64) -> Option<&'static str> {
    let age = now_ns.saturating_sub(curr.sampled_ns) > FIELD_STALE_NS;
    let frame = curr.engine_frame.saturating_add(2) < glass_frame;
    match (age, frame) {
        (true, true) => Some("stale_age,stale_frame"),
        (true, false) => Some("stale_age"),
        (false, true) => Some("stale_frame"),
        (false, false) => None,
    }
}

/// Age of the current sample, and glass frame minus the field frame. `-1` is
/// no current field. The pass does not change because these numbers exist.
fn field_facts(curr: Option<&CellField>, now_ns: u64, glass_frame: u64) -> (i64, i64) {
    let Some(curr) = curr else {
        return (-1, -1);
    };
    let age_ms = (now_ns.saturating_sub(curr.sampled_ns) / 1_000_000) as i64;
    let frame_gap = glass_frame as i64 - curr.engine_frame as i64;
    (age_ms, frame_gap)
}

/// What this pass should do, before any copy. A two-cell gap stays two
/// rectangles; the shared edge is not a merge.
fn plan_regions(
    posted: bool,
    last_full: Option<Instant>,
    now: Instant,
    now_ns: u64,
    glass_frame: u64,
    pair: Option<(Option<std::sync::Arc<CellField>>, std::sync::Arc<CellField>)>,
    discs: &[((i32, i32), i32)],
) -> Plan {
    let (age_ms, frame_gap) = field_facts(pair.as_ref().map(|(_, curr)| curr.as_ref()), now_ns, glass_frame);
    if let Some(reason) = due_reason(posted, last_full, now) {
        return Plan::Whole { n: 0, fraction: 1.0, reason, age_ms, frame_gap };
    }
    let Some((prev, curr)) = pair else {
        return Plan::Whole { n: 0, fraction: 1.0, reason: "no_field_found", age_ms, frame_gap };
    };
    if let Some(reason) = stale_reason(&curr, now_ns, glass_frame) {
        return Plan::Whole { n: 0, fraction: 1.0, reason, age_ms, frame_gap };
    }
    let read = region_read(prev.as_deref(), &curr, discs);
    let fraction = read.fraction.unwrap_or(1.0);
    let moved = if let Some(prev) = prev.as_deref() {
        matches!(read.map, DirtyMap::Regions(_) | DirtyMap::Full) && reordered_field(prev, &curr, discs)
    } else {
        false
    };
    if moved {
        return Plan::Reorder { fraction, age_ms, frame_gap };
    }
    match read.map {
        DirtyMap::Clean => Plan::Hold { age_ms, frame_gap },
        DirtyMap::Regions(rects) => Plan::Crop {
            rects,
            fraction,
            screen_w: curr.screen_w,
            screen_h: curr.screen_h,
            age_ms,
            frame_gap,
        },
        DirtyMap::Full => Plan::Whole { n: 0, fraction, reason: "full", age_ms, frame_gap },
        DirtyMap::Unknown => Plan::Whole {
            n: 0,
            fraction,
            reason: unknown_cause(prev.as_deref(), &curr),
            age_ms,
            frame_gap,
        },
    }
}

/// Log name for a `DirtyMap::Unknown` that due and stale did not take.
/// Same three early returns as `region_read`, in that order. The enum stays
/// `Unknown`.
fn unknown_cause(prev: Option<&CellField>, curr: &CellField) -> &'static str {
    let Some(prev) = prev else {
        return "field_not_paired";
    };
    let n = (curr.cols as usize).saturating_mul(curr.rows as usize);
    if curr.cols == 0
        || curr.rows == 0
        || curr.cells.len() != n
        || prev.cols != curr.cols
        || prev.rows != curr.rows
        || prev.cells.len() != n
    {
        return "shape";
    }
    "unmeasured"
}

fn glass_discs(memory: &TextMemory) -> [((i32, i32), i32); 1] {
    let glass = memory.glass();
    [(
        (glass.disc_x.load(Ordering::Relaxed), glass.disc_y.load(Ordering::Relaxed)),
        glass.disc_side.load(Ordering::Relaxed),
    )]
}

fn regions_log_line(n: usize, fraction: f32, full: bool, reason: &str, age_ms: i64, frame_gap: i64) -> String {
    format!(
        "[screen-text] regions n={n} fraction={fraction:.4} full={} reason={reason} age_ms={age_ms} frame_gap={frame_gap}",
        if full { 1 } else { 0 }
    )
}

fn hold_log_line(words: usize, pixel_age_ms: u128, engine_frame: u64) -> String {
    format!("[screen-text] hold words={words} pixel_age_ms={pixel_age_ms} engine_frame={engine_frame}")
}

fn field_size_line(fw: u32, fh: u32) -> String {
    format!("[screen-text] field size {fw}x{fh}; reading the whole frame")
}

fn take_size_note(noted: &mut bool, fw: u32, fh: u32) -> Option<String> {
    if *noted {
        return None;
    }
    *noted = true;
    Some(field_size_line(fw, fh))
}

fn should_log_hold(last: &mut Option<Instant>, now: Instant) -> bool {
    let due = match *last {
        None => true,
        Some(at) => now.saturating_duration_since(at) >= HOLD_LOG_AFTER,
    };
    if due {
        *last = Some(now);
    }
    due
}

fn word_center_in(x: i32, y: i32, w: i32, h: i32, rect: PixelRect) -> bool {
    let cx = x.saturating_add(w / 2);
    let cy = y.saturating_add(h / 2);
    cx >= rect.x && cy >= rect.y && cx < rect.x.saturating_add(rect.w) && cy < rect.y.saturating_add(rect.h)
}

fn merge_crops(posted: Option<&Reading>, succeeded: &[(PixelRect, Reading)], width: u32, height: u32) -> Reading {
    let mut text = Vec::new();
    let mut x = Vec::new();
    let mut y = Vec::new();
    let mut w = Vec::new();
    let mut h = Vec::new();
    let mut conf = Vec::new();
    if let Some(posted) = posted.filter(|reading| reading.coherent()) {
        for i in 0..posted.text.len() {
            let inside = succeeded
                .iter()
                .any(|(rect, _)| word_center_in(posted.x[i], posted.y[i], posted.w[i], posted.h[i], *rect));
            if inside {
                continue;
            }
            text.push(posted.text[i].clone());
            x.push(posted.x[i]);
            y.push(posted.y[i]);
            w.push(posted.w[i]);
            h.push(posted.h[i]);
            conf.push(posted.conf[i]);
        }
    }
    for (_, crop) in succeeded {
        text.extend(crop.text.iter().cloned());
        x.extend_from_slice(&crop.x);
        y.extend_from_slice(&crop.y);
        w.extend_from_slice(&crop.w);
        h.extend_from_slice(&crop.h);
        conf.extend_from_slice(&crop.conf);
    }
    Reading {
        seq: 0,
        engine_frame: 0,
        at: Instant::now(),
        worked: Duration::ZERO,
        width,
        height,
        text,
        x,
        y,
        w,
        h,
        conf,
    }
}

fn offset_words(reading: &mut Reading, origin_x: i32, origin_y: i32) {
    for x in &mut reading.x {
        *x = x.saturating_add(origin_x);
    }
    for y in &mut reading.y {
        *y = y.saturating_add(origin_y);
    }
}

fn crop_rgba(frame: &IngressFrame, rect: PixelRect) -> Result<(u32, u32, Vec<u8>, i32, i32), String> {
    if frame.width == 0 || frame.height == 0 || rect.w <= 0 || rect.h <= 0 {
        return Err("crop missed the frame".into());
    }
    let x0 = rect.x.max(0) as u32;
    let y0 = rect.y.max(0) as u32;
    if x0 >= frame.width || y0 >= frame.height {
        return Err("crop missed the frame".into());
    }
    let x1 = (rect.x.saturating_add(rect.w).max(0) as u32).min(frame.width);
    let y1 = (rect.y.saturating_add(rect.h).max(0) as u32).min(frame.height);
    if x0 >= x1 || y0 >= y1 {
        return Err("crop missed the frame".into());
    }
    let width = x1 - x0;
    let height = y1 - y0;
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for row in y0..y1 {
        let start = ((row * frame.width + x0) * 4) as usize;
        let end = start + (width as usize) * 4;
        if end > frame.rgba.len() {
            return Err("crop ran past the frame".into());
        }
        rgba.extend_from_slice(&frame.rgba[start..end]);
    }
    Ok((width, height, rgba, x0 as i32, y0 as i32))
}

fn ocr_crop(frame: &IngressFrame, rect: PixelRect, dir: &std::path::Path) -> Result<Reading, String> {
    let (width, height, rgba, origin_x, origin_y) = crop_rgba(frame, rect)?;
    let ppm = dir.join("crop.ppm");
    let base = dir.join("crop");
    write_ppm(&ppm, width, height, &rgba).map_err(|e| format!("ppm: {e}"))?;
    let output = Command::new("tesseract")
        .arg(&ppm)
        .arg(&base)
        .args(["--psm", "6", "tsv"])
        .output()
        .map_err(|e| format!("tesseract: {e}"))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!("tesseract exited {}: {err}", output.status));
    }
    let tsv_path = PathBuf::from(format!("{}.tsv", base.display()));
    let tsv = std::fs::read_to_string(&tsv_path).map_err(|e| format!("tsv: {e}"))?;
    let (text, x, y, w, h, conf) = parse_tsv(&tsv);
    let mut reading = Reading {
        seq: 0,
        engine_frame: 0,
        at: Instant::now(),
        worked: Duration::ZERO,
        width,
        height,
        text,
        x,
        y,
        w,
        h,
        conf,
    };
    // The rectangle's origin on the frame. Clamping is that origin when the
    // rectangle started off the glass.
    offset_words(&mut reading, origin_x, origin_y);
    Ok(reading)
}

fn publish_pass(
    memory: &TextMemory,
    seq: &mut u64,
    mut reading: Reading,
    engine_frame: u64,
    started: Instant,
    regions_line: Option<String>,
) -> bool {
    *seq += 1;
    reading.seq = *seq;
    reading.engine_frame = engine_frame;
    reading.at = Instant::now();
    reading.worked = started.elapsed();
    let n = reading.text.len();
    let ms = reading.worked.as_millis();
    let w = reading.width;
    let h = reading.height;
    if memory.publish(reading) {
        eprintln!("[screen-text] {n} words in {ms}ms (engine frame {engine_frame})");
        eprintln!("{}", pass_log_line(n, ms, engine_frame, w, h));
        if let Some(line) = regions_line {
            eprintln!("{line}");
        }
        true
    } else {
        false
    }
}

fn begin_capture(source: &mut dyn FrameSource, memory: &TextMemory) -> Result<(u64, Instant, IngressFrame), Step> {
    let started = Instant::now();
    let engine_frame = memory.glass().frame.load(Ordering::Relaxed);
    match source.next_frame() {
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
            Ok((engine_frame, started, frame))
        }
        Ok(None) => Err(Step::Miss),
        Err(error) => Err(Step::Source(error)),
    }
}

fn finish_full<F>(
    memory: &TextMemory,
    clock: &mut SamplerClock,
    seq: &mut u64,
    now: Instant,
    frame: &IngressFrame,
    engine_frame: u64,
    started: Instant,
    dir: &std::path::Path,
    regions_line: Option<String>,
    ocr_full: &mut F,
) -> Step
where
    F: FnMut(&IngressFrame, &std::path::Path) -> Result<Reading, String>,
{
    match ocr_full(frame, dir) {
        Ok(reading) => {
            if publish_pass(memory, seq, reading, engine_frame, started, regions_line) {
                clock.captured_at = Some(started);
                clock.last_full = Some(now);
            }
            Step::Gap { started }
        }
        Err(error) => Step::Ocr(error),
    }
}

fn read_frame<F>(
    memory: &TextMemory,
    clock: &mut SamplerClock,
    seq: &mut u64,
    now: Instant,
    source: &mut dyn FrameSource,
    dir: &std::path::Path,
    regions_line: Option<String>,
    ocr_full: &mut F,
) -> Step
where
    F: FnMut(&IngressFrame, &std::path::Path) -> Result<Reading, String>,
{
    match begin_capture(source, memory) {
        Ok((engine_frame, started, frame)) => {
            finish_full(memory, clock, seq, now, &frame, engine_frame, started, dir, regions_line, ocr_full)
        }
        Err(step) => step,
    }
}

/// Keep the posted book. `reorder_fraction` is the dilated share of a move;
/// a clean hold passes none. A missing capture still reads the whole frame.
fn hold_posted<F>(
    memory: &TextMemory,
    clock: &mut SamplerClock,
    seq: &mut u64,
    now: Instant,
    source: &mut dyn FrameSource,
    dir: &std::path::Path,
    age_ms: i64,
    frame_gap: i64,
    reorder_fraction: Option<f32>,
    ocr_full: &mut F,
) -> Step
where
    F: FnMut(&IngressFrame, &std::path::Path) -> Result<Reading, String>,
{
    let Some(captured_at) = clock.captured_at else {
        let line = Some(regions_log_line(0, 1.0, true, "no_capture", age_ms, frame_gap));
        return read_frame(memory, clock, seq, now, source, dir, line, ocr_full);
    };
    if let Some(held) = memory.hold(now, captured_at) {
        if should_log_hold(&mut clock.last_hold_log, now) {
            if let Some(fraction) = reorder_fraction {
                eprintln!("{}", regions_log_line(0, fraction, false, "reordered", age_ms, frame_gap));
            }
            eprintln!("{}", hold_log_line(held.words, held.pixel_age_ms, held.engine_frame));
        }
    }
    Step::Gap { started: now }
}

fn service_pass<F, C>(
    regions: bool,
    memory: &TextMemory,
    fields: &CellFieldSlot,
    clock: &mut SamplerClock,
    seq: &mut u64,
    now: Instant,
    now_ns: u64,
    source: &mut dyn FrameSource,
    dir: &std::path::Path,
    ocr_full: &mut F,
    ocr_one: &mut C,
) -> Step
where
    F: FnMut(&IngressFrame, &std::path::Path) -> Result<Reading, String>,
    C: FnMut(&IngressFrame, PixelRect, &std::path::Path) -> Result<Reading, String>,
{
    if !regions {
        return read_frame(memory, clock, seq, now, source, dir, None, ocr_full);
    }
    let posted = memory.has_reading();
    let glass_frame = memory.glass().frame.load(Ordering::Relaxed);
    let pair = fields.pair();
    if let Some(reason) = due_reason(posted, clock.last_full, now) {
        let (age_ms, frame_gap) = field_facts(pair.as_ref().map(|(_, curr)| curr.as_ref()), now_ns, glass_frame);
        let line = Some(regions_log_line(0, 1.0, true, reason, age_ms, frame_gap));
        return read_frame(memory, clock, seq, now, source, dir, line, ocr_full);
    }
    let plan = plan_regions(posted, clock.last_full, now, now_ns, glass_frame, pair, &glass_discs(memory));
    match plan {
        Plan::Hold { age_ms, frame_gap } => {
            hold_posted(memory, clock, seq, now, source, dir, age_ms, frame_gap, None, ocr_full)
        }
        Plan::Reorder { fraction, age_ms, frame_gap } => {
            hold_posted(memory, clock, seq, now, source, dir, age_ms, frame_gap, Some(fraction), ocr_full)
        }
        Plan::Whole { n, fraction, reason, age_ms, frame_gap } => {
            let line = Some(regions_log_line(n, fraction, true, reason, age_ms, frame_gap));
            read_frame(memory, clock, seq, now, source, dir, line, ocr_full)
        }
        Plan::Crop { rects, fraction, screen_w, screen_h, age_ms, frame_gap } => {
            let (engine_frame, started, frame) = match begin_capture(source, memory) {
                Ok(captured) => captured,
                Err(step) => return step,
            };
            if frame.width != screen_w || frame.height != screen_h {
                if let Some(line) = take_size_note(&mut clock.size_noted, screen_w, screen_h) {
                    eprintln!("{line}");
                }
                let line = Some(regions_log_line(rects.len(), 1.0, true, "size", age_ms, frame_gap));
                return finish_full(
                    memory,
                    clock,
                    seq,
                    now,
                    &frame,
                    engine_frame,
                    started,
                    dir,
                    line,
                    ocr_full,
                );
            }
            clock.size_noted = false;
            let posted_words = memory.copy_reading();
            let mut succeeded = Vec::new();
            for rect in &rects {
                match ocr_one(&frame, *rect, dir) {
                    Ok(reading) => succeeded.push((*rect, reading)),
                    Err(error) => eprintln!("[screen-text] crop failed: {error}"),
                }
            }
            if succeeded.is_empty() {
                return Step::Gap { started };
            }
            let reading = merge_crops(posted_words.as_ref(), &succeeded, frame.width, frame.height);
            let line = Some(regions_log_line(rects.len(), fraction, false, "crop", age_ms, frame_gap));
            if publish_pass(memory, seq, reading, engine_frame, started, line) {
                clock.captured_at = Some(started);
            }
            Step::Gap { started }
        }
    }
}

fn pass_log_line(words: usize, ms: u128, engine_frame: u64, w: u32, h: u32) -> String {
    format!("[screen-text] pass words={words} ms={ms} engine_frame={engine_frame} w={w} h={h}")
}

fn ocr_frame(frame: &IngressFrame, dir: &std::path::Path) -> Result<Reading, String> {
    let ppm = dir.join("frame.ppm");
    let base = dir.join("frame");
    write_ppm(&ppm, frame.width, frame.height, &frame.rgba).map_err(|e| format!("ppm: {e}"))?;
    // The whole output is a page. A crop of a box stays on the block mode.
    let output = Command::new("tesseract")
        .arg(&ppm)
        .arg(&base)
        .args(["--psm", "3", "tsv"])
        .output()
        .map_err(|e| format!("tesseract: {e}"))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!("tesseract exited {}: {err}", output.status));
    }
    let tsv_path = PathBuf::from(format!("{}.tsv", base.display()));
    let tsv = std::fs::read_to_string(&tsv_path).map_err(|e| format!("tsv: {e}"))?;
    let (text, x, y, w, h, conf) = parse_tsv(&tsv);
    Ok(Reading {
        seq: 0,
        engine_frame: 0,
        at: Instant::now(),
        worked: Duration::ZERO,
        width: frame.width,
        height: frame.height,
        text,
        x,
        y,
        w,
        h,
        conf,
    })
}

/// Lazy worker. One copy, one recognizer pass, one posted message. The thread
/// owns its Wayland connection and drops it while the session is hidden.
/// The region switch is read once, through `regions_choice`.
#[cfg(target_os = "linux")]
pub fn spawn(memory: Arc<TextMemory>, enabled: Arc<AtomicBool>, fields: Arc<CellFieldSlot>) {
    let regions = regions_choice(std::env::var("PRESENCE_SCREEN_REGIONS").ok().as_deref());
    let _ = thread::Builder::new().name("screen-text".into()).spawn(move || {
        let dir = std::env::temp_dir().join("presence-screen-text");
        let _ = std::fs::create_dir_all(&dir);
        let mut src: Option<WlrScreenSource> = None;
        let mut seq = 0u64;
        let mut clock = SamplerClock::default();
        loop {
            if !enabled.load(Ordering::Relaxed) {
                memory.clear();
                src = None;
                clock = SamplerClock::default();
                thread::sleep(Duration::from_millis(200));
                continue;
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
            let step = service_pass(
                regions,
                &memory,
                &fields,
                &mut clock,
                &mut seq,
                Instant::now(),
                crate::monotonic_ns(),
                src.as_mut().unwrap(),
                &dir,
                &mut |frame, dir| ocr_frame(frame, dir),
                &mut |frame, rect, dir| ocr_crop(frame, rect, dir),
            );
            match step {
                Step::Gap { started } => {
                    let spent = started.elapsed();
                    if spent < MIN_GAP {
                        thread::sleep(MIN_GAP - spent);
                    }
                }
                Step::Miss => {
                    eprintln!("[screen-text] capture returned no frame");
                    thread::sleep(Duration::from_millis(400));
                }
                Step::Source(error) => {
                    eprintln!("[screen-text] {error}");
                    src = None;
                    thread::sleep(Duration::from_millis(400));
                }
                Step::Ocr(error) => {
                    eprintln!("[screen-text] {error}");
                    thread::sleep(Duration::from_millis(400));
                }
            }
        }
    });
}

/// The Mac reader. Frames come from the shared slot ScreenCaptureKit fills.
/// A closed slot ends the thread. A missing recognizer logs once.
#[cfg(target_os = "macos")]
pub fn spawn_from_slot(memory: Arc<TextMemory>, slot: Arc<FrameSlot>, fields: Arc<CellFieldSlot>) {
    let regions = regions_choice(std::env::var("PRESENCE_SCREEN_REGIONS").ok().as_deref());
    let _ = thread::Builder::new().name("screen-text".into()).spawn(move || {
        let dir = std::env::temp_dir().join("presence-screen-text");
        let _ = std::fs::create_dir_all(&dir);
        let mut source = SlotSource::new(slot);
        let mut seq = 0u64;
        let mut clock = SamplerClock::default();
        let mut ocr_logged = false;
        loop {
            let step = service_pass(
                regions,
                &memory,
                &fields,
                &mut clock,
                &mut seq,
                Instant::now(),
                crate::monotonic_ns(),
                &mut source,
                &dir,
                &mut |frame, dir| ocr_frame(frame, dir),
                &mut |frame, rect, dir| ocr_crop(frame, rect, dir),
            );
            match step {
                Step::Gap { started } => {
                    let spent = started.elapsed();
                    if spent < MIN_GAP {
                        thread::sleep(MIN_GAP - spent);
                    }
                }
                Step::Miss => break,
                Step::Source(error) => {
                    if error != "capture closed" {
                        eprintln!("[screen-text] {error}");
                    }
                    break;
                }
                Step::Ocr(error) => {
                    if !ocr_logged {
                        eprintln!("[screen-text] {error}");
                        ocr_logged = true;
                    }
                    thread::sleep(Duration::from_millis(400));
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hp0_pass_log_line_joins_the_existing_sentence() {
        assert_eq!(
            pass_log_line(12, 2700, 4, 1920, 1080),
            "[screen-text] pass words=12 ms=2700 engine_frame=4 w=1920 h=1080",
        );
        let src = include_str!("screen_text.rs");
        assert!(src.contains("[screen-text] {n} words in {ms}ms (engine frame {engine_frame})"));
    }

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

    use crate::screen_heat::{CellField, CellFieldSlot, CellSample, SIG_DIRTY};
    use std::cell::Cell;

    const NS: u64 = 5_000_000_000;

    struct CountSource {
        width: u32,
        height: u32,
        calls: u32,
    }

    impl FrameSource for CountSource {
        fn next_frame(&mut self) -> Result<Option<IngressFrame>, String> {
            self.calls += 1;
            let n = (self.width as usize) * (self.height as usize) * 4;
            Ok(Some(IngressFrame { width: self.width, height: self.height, rgba: vec![0; n] }))
        }
    }

    fn box_word(text: &str, x: i32, y: i32, w: i32, h: i32) -> Reading {
        Reading {
            seq: 0,
            engine_frame: 0,
            at: Instant::now(),
            worked: Duration::ZERO,
            width: 0,
            height: 0,
            text: vec![text.into()],
            x: vec![x],
            y: vec![y],
            w: vec![w],
            h: vec![h],
            conf: vec![90.0],
        }
    }

    fn heat_grid(
        cols: u32,
        rows: u32,
        screen_w: u32,
        screen_h: u32,
        frame: u64,
        ns: u64,
        dirty: &[(u32, u32)],
    ) -> CellField {
        let n = (cols * rows) as usize;
        let mut cells = vec![CellSample { luma: 0.4, cb: 6.0, cr: 0.0 }; n];
        for &(c, r) in dirty {
            cells[(r * cols + c) as usize].cb = 6.0 + SIG_DIRTY / 12.0;
        }
        CellField {
            engine_frame: frame,
            sampled_ns: ns,
            cols,
            rows,
            cell_px: 40,
            screen_w,
            screen_h,
            cells,
        }
    }

    fn store_pair(slot: &CellFieldSlot, cols: u32, rows: u32, screen_w: u32, screen_h: u32, dirty: &[(u32, u32)]) {
        slot.store(Some(Arc::new(heat_grid(cols, rows, screen_w, screen_h, 10, NS, &[]))));
        slot.store(Some(Arc::new(heat_grid(cols, rows, screen_w, screen_h, 10, NS, dirty))));
    }

    fn glass_memory(frame: u64) -> (Arc<GlassStamp>, TextMemory) {
        let glass = Arc::new(GlassStamp::new());
        glass.frame.store(frame, Ordering::Relaxed);
        let memory = TextMemory::new(Arc::clone(&glass));
        (glass, memory)
    }

    fn post(memory: &TextMemory, seq: u64, words: &[(&str, i32, i32, i32, i32)]) {
        let reading = Reading {
            seq,
            engine_frame: 10,
            at: Instant::now(),
            worked: Duration::from_millis(10),
            width: 200,
            height: 200,
            text: words.iter().map(|word| word.0.to_string()).collect(),
            x: words.iter().map(|word| word.1).collect(),
            y: words.iter().map(|word| word.2).collect(),
            w: words.iter().map(|word| word.3).collect(),
            h: words.iter().map(|word| word.4).collect(),
            conf: vec![80.0; words.len()],
        };
        assert!(reading.coherent());
        assert!(memory.publish(reading));
    }

    fn fresh_clock(now: Instant) -> SamplerClock {
        SamplerClock {
            last_full: Some(now.checked_sub(Duration::from_secs(1)).expect("clock")),
            captured_at: Some(now.checked_sub(Duration::from_millis(2500)).expect("clock")),
            ..SamplerClock::default()
        }
    }

    fn drive<C>(
        regions: bool,
        memory: &TextMemory,
        fields: &CellFieldSlot,
        clock: &mut SamplerClock,
        seq: &mut u64,
        now: Instant,
        now_ns: u64,
        width: u32,
        height: u32,
        full: &Cell<u32>,
        crops: &Cell<u32>,
        mut crop: C,
    ) -> u32
    where
        C: FnMut(&IngressFrame, crate::screen_heat::PixelRect, &std::path::Path) -> Result<Reading, String>,
    {
        let mut source = CountSource { width, height, calls: 0 };
        let _ = service_pass(
            regions,
            memory,
            fields,
            clock,
            seq,
            now,
            now_ns,
            &mut source,
            std::path::Path::new("/tmp"),
            &mut |_frame, _dir| {
                full.set(full.get() + 1);
                Ok(box_word("page", 1, 2, 3, 4))
            },
            &mut |frame, rect, dir| {
                crops.set(crops.get() + 1);
                crop(frame, rect, dir)
            },
        );
        source.calls
    }

    #[test]
    fn hp3_regions_choice_is_one_only() {
        assert!(regions_choice(Some("1")));
        assert!(!regions_choice(None));
        assert!(!regions_choice(Some("")));
        assert!(!regions_choice(Some("0")));
        assert!(!regions_choice(Some("tesseract")));
    }

    #[test]
    fn hp3_a_clean_field_holds_without_a_copy() {
        let now = Instant::now();
        let (_glass, memory) = glass_memory(10);
        post(&memory, 4, &[("kept", 1, 2, 3, 4)]);
        let slot = CellFieldSlot::new();
        store_pair(&slot, 5, 5, 200, 200, &[]);
        let mut clock = fresh_clock(now);
        let mut seq = 4u64;
        let full = Cell::new(0);
        let crops = Cell::new(0);
        let frames = drive(true, &memory, &slot, &mut clock, &mut seq, now, NS, 200, 200, &full, &crops, |_, _, _| {
            Ok(box_word("nope", 0, 0, 1, 1))
        });
        assert_eq!(frames, 0);
        assert_eq!(full.get(), 0);
        assert_eq!(crops.get(), 0);
        assert_eq!(seq, 4);
        let got = memory.snapshot(now).unwrap();
        assert_eq!(got.seq, 4);
        assert_eq!(got.at, now);
        assert_eq!(got.worked, Duration::from_millis(2500));
        assert_eq!(got.text, vec!["kept".to_string()]);
        assert_eq!(
            hold_log_line(1, 2500, 10),
            "[screen-text] hold words=1 pixel_age_ms=2500 engine_frame=10"
        );
        let mut last_hold = None;
        assert!(should_log_hold(&mut last_hold, now));
        let soon = now.checked_add(Duration::from_millis(100)).expect("clock");
        assert!(!should_log_hold(&mut last_hold, soon));
        let later = now.checked_add(Duration::from_secs(1)).expect("clock");
        assert!(should_log_hold(&mut last_hold, later));
    }

    #[test]
    fn hp3_a_disc_over_the_only_change_holds() {
        let now = Instant::now();
        let (glass, memory) = glass_memory(10);
        glass.disc_x.store(80, Ordering::Relaxed);
        glass.disc_y.store(80, Ordering::Relaxed);
        glass.disc_side.store(40, Ordering::Relaxed);
        post(&memory, 4, &[("kept", 1, 2, 3, 4)]);
        let slot = CellFieldSlot::new();
        store_pair(&slot, 5, 5, 200, 200, &[(2, 2)]);
        let mut clock = fresh_clock(now);
        let mut seq = 4u64;
        let full = Cell::new(0);
        let crops = Cell::new(0);
        let frames = drive(true, &memory, &slot, &mut clock, &mut seq, now, NS, 200, 200, &full, &crops, |_, _, _| {
            Ok(box_word("nope", 0, 0, 1, 1))
        });
        assert_eq!((frames, full.get(), crops.get(), seq), (0, 0, 0, 4));
    }

    #[test]
    fn hp3_regions_replace_words_inside_the_rectangle() {
        let now = Instant::now();
        // Field frame 14, glass 16: behind by 2 is still fresh, and the posted
        // frame is the glass value loaded before the copy, not the field's 14.
        let (_glass, memory) = glass_memory(16);
        post(&memory, 4, &[("aye", 80, 80, 20, 20), ("out", 0, 0, 10, 10)]);
        let slot = CellFieldSlot::new();
        slot.store(Some(Arc::new(heat_grid(5, 5, 200, 200, 14, NS, &[]))));
        slot.store(Some(Arc::new(heat_grid(5, 5, 200, 200, 14, NS, &[(2, 2)]))));
        let mut clock = fresh_clock(now);
        let stamped = clock.last_full;
        let mut seq = 4u64;
        let full = Cell::new(0);
        let crops = Cell::new(0);
        let frames = drive(true, &memory, &slot, &mut clock, &mut seq, now, NS, 200, 200, &full, &crops, |_, rect, _| {
            let mut word = box_word("new", 5, 6, 8, 8);
            offset_words(&mut word, rect.x, rect.y);
            Ok(word)
        });
        assert_eq!((frames, full.get(), crops.get()), (1, 0, 1));
        assert_eq!(seq, 5);
        assert_eq!(clock.last_full, stamped);
        let got = memory.snapshot(Instant::now()).unwrap();
        assert_eq!(got.text, vec!["out".to_string(), "new".to_string()]);
        assert_eq!((got.x[1], got.y[1]), (45, 46));
        assert!(got.coherent());
        assert_eq!((got.width, got.height, got.engine_frame, got.seq), (200, 200, 16, 5));
        let mut local = box_word("new", 5, 6, 8, 8);
        offset_words(&mut local, 40, 40);
        assert_eq!((local.x[0], local.y[0]), (45, 46));
        assert_eq!(
            regions_log_line(1, 9.0f32 / 25.0, false, "crop", 0, 0),
            "[screen-text] regions n=1 fraction=0.3600 full=0 reason=crop age_ms=0 frame_gap=0"
        );
    }

    #[test]
    fn hp3_whole_frame_reason_names_the_gate() {
        let now = Instant::now();
        assert_eq!(due_reason(false, None, now), Some("due_unposted"));
        assert_eq!(due_reason(true, None, now), Some("due_unstamped"));
        let earlier = now.checked_sub(FULL_READ_AFTER).expect("clock");
        assert_eq!(due_reason(true, Some(earlier), now), Some("due_30s"));
        assert_eq!(due_reason(true, Some(now), now), None);

        let fresh = heat_grid(1, 1, 40, 40, 10, NS, &[]);
        assert_eq!(stale_reason(&fresh, NS, 12), None);
        assert_eq!(stale_reason(&fresh, NS + FIELD_STALE_NS, 10), None);
        assert_eq!(stale_reason(&fresh, NS + FIELD_STALE_NS + 1, 10), Some("stale_age"));
        assert_eq!(stale_reason(&fresh, NS, 13), Some("stale_frame"));
        assert_eq!(stale_reason(&fresh, NS + FIELD_STALE_NS + 1, 13), Some("stale_age,stale_frame"));

        let missing = plan_regions(true, Some(now), now, NS, 10, None, &[]);
        match missing {
            Plan::Whole { reason, age_ms, frame_gap, n, fraction } => {
                assert_eq!((reason, age_ms, frame_gap, n, fraction), ("no_field_found", -1, -1, 0, 1.0));
            }
            _ => panic!("a missing slot is no_field_found"),
        }

        let curr = Arc::new(heat_grid(1, 1, 40, 40, 10, NS, &[]));
        let unpaired = plan_regions(true, Some(now), now, NS, 10, Some((None, curr)), &[]);
        match unpaired {
            Plan::Whole { reason, age_ms, frame_gap, fraction, .. } => {
                assert_eq!((reason, age_ms, frame_gap, fraction), ("field_not_paired", 0, 0, 1.0));
            }
            _ => panic!("no previous field is field_not_paired"),
        }

        let stale = Arc::new(heat_grid(1, 1, 40, 40, 10, NS, &[]));
        let aged = plan_regions(true, Some(now), now, NS + FIELD_STALE_NS + 1_000_000, 13, Some((None, stale)), &[]);
        match aged {
            Plan::Whole { reason, age_ms, frame_gap, .. } => {
                assert_eq!(reason, "stale_age,stale_frame");
                assert_eq!((age_ms, frame_gap), (501, 3));
            }
            _ => panic!("age and frame both stale"),
        }
    }

    #[test]
    fn hp3_a_failed_crop_keeps_those_words() {
        let now = Instant::now();
        let (_glass, memory) = glass_memory(10);
        post(
            &memory,
            4,
            &[("aye", 10, 80, 20, 20), ("bee", 100, 80, 20, 20), ("see", 260, 10, 10, 10)],
        );
        let slot = CellFieldSlot::new();
        store_pair(&slot, 8, 5, 320, 200, &[(0, 2), (3, 2)]);
        let mut clock = fresh_clock(now);
        let mut seq = 4u64;
        let full = Cell::new(0);
        let crops = Cell::new(0);
        let frames = drive(true, &memory, &slot, &mut clock, &mut seq, now, NS, 320, 200, &full, &crops, |_, rect, _| {
            if rect.x == 0 {
                Ok(box_word("new", rect.x + 4, rect.y + 10, 10, 10))
            } else {
                Err("missed the block".into())
            }
        });
        assert_eq!((frames, full.get(), crops.get()), (1, 0, 2));
        assert_eq!(seq, 5);
        let got = memory.snapshot(Instant::now()).unwrap();
        assert_eq!(got.text, vec!["bee".to_string(), "see".to_string(), "new".to_string()]);
        assert!(got.coherent());

        let (_glass, memory) = glass_memory(10);
        post(&memory, 4, &[("aye", 80, 80, 20, 20)]);
        let slot = CellFieldSlot::new();
        store_pair(&slot, 5, 5, 200, 200, &[(2, 2)]);
        let mut clock = fresh_clock(now);
        let mut seq = 4u64;
        let full = Cell::new(0);
        let crops = Cell::new(0);
        let frames = drive(true, &memory, &slot, &mut clock, &mut seq, now, NS, 200, 200, &full, &crops, |_, _, _| {
            Err("missed the block".into())
        });
        assert_eq!((frames, full.get(), crops.get(), seq), (1, 0, 1, 4));
        assert_eq!(memory.snapshot(Instant::now()).unwrap().text, vec!["aye".to_string()]);
    }

    #[test]
    fn hp3_full_unknown_stale_size_and_the_clock_read_the_whole_frame() {
        let now = Instant::now();
        let full_reads = |setup: &mut dyn FnMut(&TextMemory, &CellFieldSlot, &mut SamplerClock), width, height, now_ns| {
            let (_glass, memory) = glass_memory(10);
            post(&memory, 4, &[("kept", 1, 2, 3, 4)]);
            let slot = CellFieldSlot::new();
            let mut clock = fresh_clock(now);
            setup(&memory, &slot, &mut clock);
            let mut seq = 4u64;
            let full = Cell::new(0);
            let crops = Cell::new(0);
            let frames = drive(
                true,
                &memory,
                &slot,
                &mut clock,
                &mut seq,
                now,
                now_ns,
                width,
                height,
                &full,
                &crops,
                |_, _, _| Ok(box_word("crop", 0, 0, 1, 1)),
            );
            (frames, full.get(), crops.get())
        };

        let whole = full_reads(
            &mut |_, slot, _| store_pair(slot, 5, 5, 100, 100, &[(0, 0)]),
            100,
            100,
            NS,
        );
        assert_eq!(whole, (1, 1, 0), "full");

        let unpaired = full_reads(&mut |_, slot, _| slot.store(Some(Arc::new(heat_grid(5, 5, 200, 200, 10, NS, &[])))), 200, 200, NS);
        assert_eq!(unpaired, (1, 1, 0), "field_not_paired");

        let empty = full_reads(&mut |_, _, _| {}, 200, 200, NS);
        assert_eq!(empty, (1, 1, 0), "no_field_found");

        let stale_ns = full_reads(&mut |_, slot, _| store_pair(slot, 5, 5, 200, 200, &[]), 200, 200, NS + FIELD_STALE_NS + 1);
        assert_eq!(stale_ns, (1, 1, 0), "stale ns");

        let fresh_ns = {
            let (_glass, memory) = glass_memory(10);
            post(&memory, 4, &[("kept", 1, 2, 3, 4)]);
            let slot = CellFieldSlot::new();
            store_pair(&slot, 5, 5, 200, 200, &[]);
            let mut clock = fresh_clock(now);
            let mut seq = 4u64;
            let full = Cell::new(0);
            let crops = Cell::new(0);
            let frames = drive(true, &memory, &slot, &mut clock, &mut seq, now, NS + FIELD_STALE_NS, 200, 200, &full, &crops, |_, _, _| {
                Ok(box_word("crop", 0, 0, 1, 1))
            });
            (frames, full.get(), crops.get(), seq)
        };
        assert_eq!(fresh_ns, (0, 0, 0, 4), "500 ms is still fresh");

        let behind = full_reads(
            &mut |memory, slot, _| {
                memory.glass().frame.store(13, Ordering::Relaxed);
                store_pair(slot, 5, 5, 200, 200, &[]);
            },
            200,
            200,
            NS,
        );
        assert_eq!(behind, (1, 1, 0), "engine frame behind by 3");

        let caught_up = {
            let (_glass, memory) = glass_memory(12);
            post(&memory, 4, &[("kept", 1, 2, 3, 4)]);
            let slot = CellFieldSlot::new();
            store_pair(&slot, 5, 5, 200, 200, &[]);
            let mut clock = fresh_clock(now);
            let mut seq = 4u64;
            let full = Cell::new(0);
            let crops = Cell::new(0);
            let frames = drive(true, &memory, &slot, &mut clock, &mut seq, now, NS, 200, 200, &full, &crops, |_, _, _| {
                Ok(box_word("crop", 0, 0, 1, 1))
            });
            (frames, full.get(), seq)
        };
        assert_eq!(caught_up, (0, 0, 4), "engine frame behind by 2 still holds");

        let mismatch = {
            let (_glass, memory) = glass_memory(10);
            post(&memory, 4, &[("kept", 1, 2, 3, 4)]);
            let slot = CellFieldSlot::new();
            store_pair(&slot, 5, 5, 200, 200, &[(2, 2)]);
            let mut clock = fresh_clock(now);
            let mut seq = 4u64;
            let full = Cell::new(0);
            let crops = Cell::new(0);
            let frames = drive(true, &memory, &slot, &mut clock, &mut seq, now, NS, 199, 200, &full, &crops, |_, _, _| {
                Ok(box_word("crop", 0, 0, 1, 1))
            });
            assert!(clock.size_noted);
            let frames_fit = drive(true, &memory, &slot, &mut clock, &mut seq, now, NS, 200, 200, &full, &crops, |_, _, _| {
                Ok(box_word("crop", 0, 0, 1, 1))
            });
            assert!(!clock.size_noted);
            (frames, full.get(), crops.get(), frames_fit)
        };
        assert_eq!(mismatch, (1, 1, 1, 1), "size mismatch then a fit");

        let no_reading = {
            let (_glass, memory) = glass_memory(10);
            let slot = CellFieldSlot::new();
            store_pair(&slot, 5, 5, 200, 200, &[]);
            let mut clock = fresh_clock(now);
            let mut seq = 0u64;
            let full = Cell::new(0);
            let crops = Cell::new(0);
            let frames = drive(true, &memory, &slot, &mut clock, &mut seq, now, NS, 200, 200, &full, &crops, |_, _, _| {
                Ok(box_word("crop", 0, 0, 1, 1))
            });
            (frames, full.get(), crops.get())
        };
        assert_eq!(no_reading, (1, 1, 0), "no posted reading");

        let aged = full_reads(
            &mut |_, slot, clock| {
                store_pair(slot, 5, 5, 200, 200, &[]);
                clock.last_full = Some(now.checked_sub(Duration::from_secs(30)).expect("clock"));
            },
            200,
            200,
            NS,
        );
        assert_eq!(aged, (1, 1, 0), "30 s clock");

        let not_yet = {
            let (_glass, memory) = glass_memory(10);
            post(&memory, 4, &[("kept", 1, 2, 3, 4)]);
            let slot = CellFieldSlot::new();
            store_pair(&slot, 5, 5, 200, 200, &[]);
            let mut clock = fresh_clock(now);
            clock.last_full = Some(now.checked_sub(Duration::from_secs(30) - Duration::from_millis(1)).expect("clock"));
            let mut seq = 4u64;
            let full = Cell::new(0);
            let crops = Cell::new(0);
            let frames = drive(true, &memory, &slot, &mut clock, &mut seq, now, NS, 200, 200, &full, &crops, |_, _, _| {
                Ok(box_word("crop", 0, 0, 1, 1))
            });
            (frames, full.get(), seq)
        };
        assert_eq!(not_yet, (0, 0, 4), "just under 30 s holds");

        let mut noted = false;
        assert_eq!(
            take_size_note(&mut noted, 1920, 1080).as_deref(),
            Some("[screen-text] field size 1920x1080; reading the whole frame")
        );
        assert!(take_size_note(&mut noted, 1920, 1080).is_none());
    }

    #[test]
    fn hp3_a_crop_does_not_reset_the_full_read_clock() {
        let now = Instant::now();
        let (_glass, memory) = glass_memory(10);
        post(&memory, 4, &[("aye", 80, 80, 20, 20), ("out", 0, 0, 10, 10)]);
        let slot = CellFieldSlot::new();
        store_pair(&slot, 5, 5, 200, 200, &[(2, 2)]);
        let mut clock = fresh_clock(now);
        let started = now.checked_sub(Duration::from_secs(29)).expect("clock");
        clock.last_full = Some(started);
        let mut seq = 4u64;
        let full = Cell::new(0);
        let crops = Cell::new(0);
        let _ = drive(true, &memory, &slot, &mut clock, &mut seq, now, NS, 200, 200, &full, &crops, |_, _, _| {
            Ok(box_word("new", 50, 50, 8, 8))
        });
        assert_eq!(full.get(), 0);
        assert_eq!(clock.last_full, Some(started));
        store_pair(&slot, 5, 5, 200, 200, &[]);
        let later = now.checked_add(Duration::from_secs(2)).expect("clock");
        let _ = drive(true, &memory, &slot, &mut clock, &mut seq, later, NS, 200, 200, &full, &crops, |_, _, _| {
            Ok(box_word("new", 50, 50, 8, 8))
        });
        assert_eq!(full.get(), 1, "31 s after the full read, the crop did not move the clock");
    }

    #[test]
    fn hp3_the_switch_off_reads_the_whole_frame() {
        let now = Instant::now();
        let (_glass, memory) = glass_memory(10);
        post(&memory, 4, &[("kept", 1, 2, 3, 4)]);
        let slot = CellFieldSlot::new();
        store_pair(&slot, 5, 5, 200, 200, &[]);
        let mut clock = fresh_clock(now);
        let mut seq = 4u64;
        let full = Cell::new(0);
        let crops = Cell::new(0);
        let frames = drive(false, &memory, &slot, &mut clock, &mut seq, now, NS, 200, 200, &full, &crops, |_, _, _| {
            Ok(box_word("crop", 0, 0, 1, 1))
        });
        assert_eq!((frames, full.get(), crops.get()), (1, 1, 0));
        assert_eq!(memory.snapshot(Instant::now()).unwrap().text, vec!["page".to_string()]);
    }

    #[test]
    fn hp3_page_slice_keeps_one_psm3_command() {
        let src = include_str!("screen_text.rs");
        let ocr_at = src.find("fn ocr_frame").unwrap();
        let spawn_at = src.find("pub fn spawn").unwrap();
        let crop_at = src.find("fn ocr_crop").unwrap();
        assert!(crop_at < ocr_at);
        let ocr = &src[ocr_at..spawn_at];
        assert_eq!(ocr.matches("Command::new(\"tesseract\")").count(), 1);
        assert!(ocr.contains("[\"--psm\", \"3\", \"tsv\"]"));
        assert!(!ocr.contains("--dpi"));
        assert!(!ocr.contains("\"6\""));
        let crop = &src[crop_at..ocr_at];
        assert!(crop.contains("[\"--psm\", \"6\", \"tsv\"]"));
        assert!(crop.contains("offset_words"));
        assert!(src.contains("const MIN_GAP: Duration = Duration::from_millis(100)"));
        assert!(src.contains("pub const MAX_AGE: Duration = Duration::from_secs(8)"));
    }

    fn whole(plan: Plan) -> (&'static str, i64, i64, usize, f32) {
        match plan {
            Plan::Whole { reason, age_ms, frame_gap, n, fraction } => (reason, age_ms, frame_gap, n, fraction),
        Plan::Hold { .. } => panic!("expected a whole frame, got a hold"),
        Plan::Reorder { .. } => panic!("expected a whole frame, got a reorder"),
        Plan::Crop { .. } => panic!("expected a whole frame, got a crop"),
        }
    }

    #[test]
    fn hp6_names_an_empty_slot_and_an_unpaired_field() {
        let now = Instant::now();
        let posted = Some(now);
        assert_eq!(
            whole(plan_regions(true, posted, now, NS, 10, None, &[])),
            ("no_field_found", -1, -1, 0, 1.0)
        );

        let curr = Arc::new(heat_grid(1, 1, 40, 40, 10, NS, &[]));
        assert_eq!(
            whole(plan_regions(true, posted, now, NS, 10, Some((None, Arc::clone(&curr))), &[])),
            ("field_not_paired", 0, 0, 0, 1.0)
        );

        let prev = Arc::new(heat_grid(1, 1, 40, 40, 10, NS, &[]));
        let wider = Arc::new(heat_grid(2, 1, 80, 40, 11, NS, &[]));
        assert_eq!(
            whole(plan_regions(true, posted, now, NS, 11, Some((Some(prev), wider)), &[])),
            ("shape", 0, 0, 0, 1.0)
        );

        let mut quiet_prev = heat_grid(1, 1, 40, 40, 10, NS, &[]);
        let mut quiet_curr = heat_grid(1, 1, 40, 40, 11, NS, &[]);
        quiet_prev.cells[0].luma = -1.0;
        quiet_curr.cells[0].luma = -1.0;
        assert_eq!(
            whole(plan_regions(
                true,
                posted,
                now,
                NS,
                11,
                Some((Some(Arc::new(quiet_prev)), Arc::new(quiet_curr))),
                &[],
            )),
            ("unmeasured", 0, 0, 0, 1.0)
        );

        let aged = Arc::new(heat_grid(1, 1, 40, 40, 10, NS, &[]));
        assert_eq!(
            whole(plan_regions(
                true,
                posted,
                now,
                NS + FIELD_STALE_NS + 1_000_000,
                10,
                Some((None, aged)),
                &[],
            )),
            ("stale_age", 501, 0, 0, 1.0)
        );

        let first_prev = Arc::new(heat_grid(1, 1, 40, 40, 10, NS, &[]));
        let first_curr = Arc::new(heat_grid(1, 1, 40, 40, 11, NS, &[]));
        assert!(matches!(
            plan_regions(true, posted, now, NS, 11, Some((Some(first_prev), Arc::clone(&first_curr))), &[]),
            Plan::Hold { age_ms: 0, frame_gap: 0 }
        ));
        let second_curr = Arc::new(heat_grid(1, 1, 40, 40, 12, NS, &[]));
        assert!(matches!(
            plan_regions(true, posted, now, NS, 12, Some((Some(first_curr), second_curr)), &[]),
            Plan::Hold { age_ms: 0, frame_gap: 0 }
        ));
    }

    fn blank_field(cols: u32, rows: u32, screen_w: u32, screen_h: u32, frame: u64) -> CellField {
        let n = (cols * rows) as usize;
        CellField {
            engine_frame: frame,
            sampled_ns: NS,
            cols,
            rows,
            cell_px: 40,
            screen_w,
            screen_h,
            cells: vec![CellSample { luma: 0.4, cb: 6.0, cr: 0.0 }; n],
        }
    }

    /// Swap the crossing signatures at two cells. Every other cell stays put.
    fn swapped(cols: u32, rows: u32, screen_w: u32, screen_h: u32, a: (u32, u32), b: (u32, u32)) -> (CellField, CellField) {
        let mut prev = blank_field(cols, rows, screen_w, screen_h, 10);
        let mut curr = blank_field(cols, rows, screen_w, screen_h, 10);
        let ia = (a.1 * cols + a.0) as usize;
        let ib = (b.1 * cols + b.0) as usize;
        prev.cells[ib].cb = 8.0;
        curr.cells[ia].cb = 8.0;
        curr.cells[ib].cb = 6.0;
        (prev, curr)
    }

    #[test]
    fn hp7_due_stale_and_an_unusable_pair_still_read() {
        let now = Instant::now();
        let posted = Some(now);
        let (prev, curr) = swapped(5, 5, 200, 200, (1, 1), (2, 1));
        let pair = Some((Some(Arc::new(prev)), Arc::new(curr)));
        let read = region_read(pair.as_ref().unwrap().0.as_deref(), &pair.as_ref().unwrap().1, &[]);
        assert!(matches!(read.map, DirtyMap::Full));
        let dilated = read.fraction.expect("dilated fraction");

        let earlier = now.checked_sub(FULL_READ_AFTER).expect("clock");
        assert_eq!(
            whole(plan_regions(true, Some(earlier), now, NS, 10, pair.clone(), &[])),
            ("due_30s", 0, 0, 0, 1.0)
        );

        assert_eq!(
            whole(plan_regions(true, posted, now, NS + FIELD_STALE_NS + 1_000_000, 10, pair.clone(), &[])).0,
            "stale_age"
        );
        assert_eq!(
            whole(plan_regions(true, posted, now, NS, 10, None, &[])),
            ("no_field_found", -1, -1, 0, 1.0)
        );
        assert_eq!(
            whole(plan_regions(true, posted, now, NS, 10, Some((None, Arc::clone(&pair.as_ref().unwrap().1))), &[])),
            ("field_not_paired", 0, 0, 0, 1.0)
        );

        let mut wider = blank_field(6, 5, 240, 200, 10);
        wider.cells[0].cb = 8.0;
        assert_eq!(
            whole(plan_regions(
                true,
                posted,
                now,
                NS,
                10,
                Some((Some(Arc::new(blank_field(5, 5, 200, 200, 10))), Arc::new(wider))),
                &[],
            )),
            ("shape", 0, 0, 0, 1.0)
        );

        let mut dark_prev = blank_field(5, 5, 200, 200, 10);
        let mut dark_curr = blank_field(5, 5, 200, 200, 10);
        for cell in dark_prev.cells.iter_mut().chain(dark_curr.cells.iter_mut()) {
            cell.luma = -1.0;
        }
        dark_prev.cells[6].cb = 8.0;
        dark_curr.cells[7].cb = 8.0;
        assert_eq!(
            whole(plan_regions(
                true,
                posted,
                now,
                NS,
                10,
                Some((Some(Arc::new(dark_prev)), Arc::new(dark_curr))),
                &[],
            )),
            ("unmeasured", 0, 0, 0, 1.0)
        );

        let quiet = Arc::new(blank_field(5, 5, 200, 200, 10));
        let quiet_next = Arc::new(blank_field(5, 5, 200, 200, 11));
        assert!(matches!(
            plan_regions(true, posted, now, NS, 11, Some((Some(quiet), quiet_next)), &[]),
            Plan::Hold { .. }
        ));

        match plan_regions(true, posted, now, NS, 10, pair, &[]) {
            Plan::Reorder { fraction, age_ms, frame_gap } => {
                assert_eq!((age_ms, frame_gap), (0, 0));
                assert!((fraction - dilated).abs() < 1e-6, "fraction {fraction} dilated {dilated}");
            }
            Plan::Hold { .. } => panic!("a full swap is a reorder, got a hold"),
            Plan::Whole { .. } => panic!("a full swap is a reorder, got a whole frame"),
            Plan::Crop { .. } => panic!("a full swap is a reorder, got a crop"),
        }

        let (prev, mut curr) = swapped(10, 10, 400, 400, (1, 1), (2, 1));
        curr.cells[(8 * 10 + 8) as usize].cb = 6.0 + SIG_DIRTY / 12.0;
        let read = region_read(Some(&prev), &curr, &[]);
        let DirtyMap::Regions(rects) = read.map.clone() else {
            panic!("one unexplained cell stays regions, got {:?}", read.map);
        };
        match plan_regions(true, posted, now, NS, 10, Some((Some(Arc::new(prev)), Arc::new(curr))), &[]) {
            Plan::Crop { rects: got, fraction, .. } => {
                assert_eq!(got, rects);
                assert_eq!(fraction, read.fraction.expect("fraction"));
            }
            Plan::Hold { .. } => panic!("an unexplained cell stays a crop, got a hold"),
            Plan::Reorder { .. } => panic!("an unexplained cell stays a crop, got a reorder"),
            Plan::Whole { .. } => panic!("an unexplained cell stays a crop, got a whole frame"),
        }
    }

    #[test]
    fn hp7_a_reorder_holds_without_a_copy() {
        let now = Instant::now();
        let (_glass, memory) = glass_memory(10);
        post(&memory, 4, &[("kept", 1, 2, 3, 4)]);
        let (prev, curr) = swapped(5, 5, 200, 200, (1, 1), (2, 1));
        let read = region_read(Some(&prev), &curr, &[]);
        let fraction = read.fraction.expect("fraction");
        let slot = CellFieldSlot::new();
        slot.store(Some(Arc::new(prev)));
        slot.store(Some(Arc::new(curr)));
        let mut clock = fresh_clock(now);
        let stamped = clock.last_full;
        let mut seq = 4u64;
        let full = Cell::new(0);
        let crops = Cell::new(0);
        let frames = drive(true, &memory, &slot, &mut clock, &mut seq, now, NS, 200, 200, &full, &crops, |_, _, _| {
            Ok(box_word("nope", 0, 0, 1, 1))
        });
        assert_eq!((frames, full.get(), crops.get(), seq), (0, 0, 0, 4));
        assert_eq!(clock.last_full, stamped);
        assert_eq!(clock.last_hold_log, Some(now));
        let got = memory.snapshot(now).unwrap();
        assert_eq!(got.seq, 4);
        assert_eq!(got.text, vec!["kept".to_string()]);
        assert_eq!(got.worked, Duration::from_millis(2500));
        let line = regions_log_line(0, fraction, false, "reordered", 0, 0);
        assert!(line.contains("reason=reordered"), "{line}");
        assert!(line.contains("n=0"), "{line}");
        assert!(line.contains("full=0"), "{line}");
        assert_eq!(
            line,
            format!("[screen-text] regions n=0 fraction={fraction:.4} full=0 reason=reordered age_ms=0 frame_gap=0")
        );
        let soon = now.checked_add(Duration::from_millis(100)).expect("clock");
        let _ = drive(true, &memory, &slot, &mut clock, &mut seq, soon, NS, 200, 200, &full, &crops, |_, _, _| {
            Ok(box_word("nope", 0, 0, 1, 1))
        });
        assert_eq!(clock.last_hold_log, Some(now), "the reorder line shares the one-second hold gate");
        assert_eq!(seq, 4);

        let mut bare = fresh_clock(now);
        bare.captured_at = None;
        let mut bare_seq = 4u64;
        let bare_full = Cell::new(0);
        let frames = drive(true, &memory, &slot, &mut bare, &mut bare_seq, now, NS, 200, 200, &bare_full, &crops, |_, _, _| {
            Ok(box_word("nope", 0, 0, 1, 1))
        });
        assert_eq!((frames, bare_full.get(), crops.get()), (1, 1, 0), "no capture still reads the whole frame");

        let (_glass, memory) = glass_memory(10);
        post(&memory, 4, &[("kept", 1, 2, 3, 4)]);
        let mut clock = fresh_clock(now);
        let mut seq = 4u64;
        let full = Cell::new(0);
        let crops = Cell::new(0);
        let frames = drive(false, &memory, &slot, &mut clock, &mut seq, now, NS, 200, 200, &full, &crops, |_, _, _| {
            Ok(box_word("crop", 0, 0, 1, 1))
        });
        assert_eq!((frames, full.get(), crops.get()), (1, 1, 0));
        assert_eq!(memory.snapshot(Instant::now()).unwrap().text, vec!["page".to_string()]);
        let src = include_str!("screen_text.rs");
        let off = src.find("if !regions").expect("switch");
        let plan = src[off..].find("plan_regions").expect("plan");
        assert!(!src[off..off + plan].contains("reordered"));
    }
}
