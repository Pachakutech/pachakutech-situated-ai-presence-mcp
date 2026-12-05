//! Situated snapshot. `PSTG` is one heat observation. `PSTF` is one mouth clip.
//!
//! The bytes of each line are the datagram: one JSON object, no length prefix,
//! and no trailing newline. `sampledNs` and `playheadOriginNs` are
//! `CLOCK_MONOTONIC` nanoseconds on this host, supplied by the caller. This
//! module does not read the clock and does not read `PRESENCE_STAGE`.
//! AO1 is the first caller. Until then the overlay does not reference `stage`.

#![allow(dead_code)] // AO1 publishes. This ticket only names the datagram.

use crate::speech::faceanim::{shape_target, Cue};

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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn ao0_overlay_does_not_name_stage() {
        let src = include_str!("overlay.rs");
        assert!(!src.contains("stage::"));
    }
}
