//! Skinned-proxy avatar producer. `evaluate` is the CPU oracle: morph, linear
//! blend, then barycentric reconstruct into rigid `AnimatedSplatGpu` records.
//! `avatar_expand` is the live consumer when its dispatch matches that oracle
//! on this device. `gpu_layout.rs` and the projection shader stay as they are.
//!
//! The overlay loop ticks this at 30 Hz and draws the projected discs. Speech
//! stays out: `FaceFrame` is demo motion or a socket command.
pub mod aim;
pub mod appearance;
pub mod debug;
pub mod deform;
pub mod glb;
pub mod math;
pub mod rig;
pub mod splatbind;
#[cfg(test)]
mod tests;

use crate::actors::gpu_layout::{
    to_gpu_splat, AnimatedSplatGpu, DualQuatGpu, ProjectionUniformsGpu, FLAG_SOFT_GAUSSIAN_FALLOFF,
};
use crate::actors::scene_memory::GaussianSplat;
use crate::pipeline::SplatPipeline;
use crate::protocol::AvatarCommand;
use deform::{DeformStats, ProxyMesh, Reconstructor};
use math::*;
use rig::Rig;
use splatbind::SplatBinding;
use std::path::Path;

/// Time-varying face input. Written by whatever drives speech later
/// (text_to_cues); the avatar only consumes it. `morphs[i]` weights mesh
/// morph target i (empty = all zero).
#[derive(Clone, Default, Debug)]
pub struct FaceFrame {
    /// 0.0 closed .. 1.0 fully open (manifest jaw_max_open_deg).
    pub jaw_open: f32,
    pub morphs: Vec<f32>,
}

#[derive(Clone, Copy, Debug)]
pub struct RootState {
    pub pos: [f32; 3],
    /// Radians about +Y; 0 faces +Z.
    pub yaw: f32,
}

pub struct AvatarActor {
    pub mesh: ProxyMesh,
    pub rig: Rig,
    pub binding: SplatBinding,
    recon: Reconstructor,
    pub appearance: appearance::Appearance,
    pub jaw_joint: Option<usize>,
    pub jaw_axis: [f32; 3],
    pub jaw_max_rad: f32,
    pub ground_offset: f32,
    pub face: FaceFrame,
    pub root: RootState,
    clip: Option<String>,
    clip_time: f32,
    clip_loop: bool,
    walk_target: Option<[f32; 2]>,
    /// When set, the tick sways yaw and opens the jaw. Socket controls clear it.
    pub demo_motion: bool,
    /// Text -> audio -> face. Idle (no thread, no processes) until the first speak.
    pub speech: crate::speech::Speaker,
    /// Drawn on the layer. Presence-scoped by default: false until a presence binds the body.
    pub visible: bool,
    /// PRESENCE_AVATAR_AUTOLOAD=1: stay visible with demo sway regardless of presences.
    pub autoload: bool,
    /// The presence that currently owns this body.
    pub bound_presence: Option<String>,
    /// True while an utterance is actually playing. The point reads this.
    talking: bool,
    /// Set for one tick when an utterance finishes, so the overlay can drop a speech-held mark.
    speech_ended: bool,
    /// Pose clock. Theta 0 is the arms-down frame of `Point`.
    aim: aim::AimSpring,
    /// Body yaw. Tracks `aim_yaw` of the commanded angle, not of `aim.theta`,
    /// so the arms can pass a side frame while the body stays facing forward.
    yaw_aim: aim::AimSpring,
    /// Restarts when speech or the mark changes. The springs do not.
    gesture: aim::GestureClock,
    /// `(commanded, yaw_cmd)` from the last `steer`, before the springs.
    gesture_cmd: (f32, f32),
    /// `Point` arm joints copied onto the breath. Empty when those names are absent.
    point_joints: Vec<usize>,
    time: f32,
    posed_verts: Vec<[f32; 3]>,
    pub posed: Vec<GaussianSplat>,
    pub stats: DeformStats,
    /// Scratch for `skin_matrices_into`. Kept so a tick does not allocate them.
    skin_world: Vec<math::Mat4>,
    skin_mats: Vec<math::Mat4>,
    /// Packed GPU records for the ranged upload. Capacity stays at the splat count.
    gpu_scratch: Vec<AnimatedSplatGpu>,
}

/// World Y at the disc center. Aim uses that center, so this height is the
/// pointing anchor. 1.28 m is the upper chest on the seated export (`spine01`,
/// where the breasts sit). A standing pose would move it with the chest.
const CAMERA_LOOK_Y: f32 = 1.28;

/// Focal length in layer-edges. 1.55 fills the square with the seated figure.
/// A raised arm at a quarter turn still lands inside the layer.
const FOCAL_PER_EDGE: f32 = 1.55;

/// Rigid camera: on +Z, looking at the upper chest, with the body upright.
/// `Rx(π)` turns the face (+Z) toward the camera and keeps skeleton +X
/// (her left) on the viewer's right. `Ry(π)` did the same face turn and
/// also swapped left and right, so `wrist.L` read as her right arm.
/// Translation is `-R * camera`.
fn body_camera_dq() -> DualQuatGpu {
    let q = quat_axis_angle([1.0, 0.0, 0.0], std::f32::consts::PI);
    let cam_y = CAMERA_LOOK_Y;
    let cam_z = 2.55_f32;
    let t = [0.0_f32, cam_y, cam_z];
    let dual = quat_mul([t[0], t[1], t[2], 0.0], q);
    DualQuatGpu {
        real: [q[3], q[0], q[1], q[2]],
        dual: [dual[3] * 0.5, dual[0] * 0.5, dual[1] * 0.5, dual[2] * 0.5],
    }
}

/// Which body a manifest names. An absent `backend` key is `Legacy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Backend {
    Legacy,
    LocalGaussian,
    Ace,
}

/// `backend` on a manifest object. An absent key is today's Gaussian.
/// `"local_gaussian"` opts into the clip-name check. `"ace_omniverse"` is a
/// stage bundle, not a skinned body. Any other string is an error.
pub(crate) fn manifest_backend(value: &serde_json::Value) -> Result<Backend, String> {
    let Some(field) = value.get("backend") else {
        return Ok(Backend::Legacy);
    };
    let Some(name) = field.as_str() else {
        return Err(format!("manifest backend {field}"));
    };
    match name {
        "local_gaussian" => Ok(Backend::LocalGaussian),
        "ace_omniverse" => Ok(Backend::Ace),
        other => Err(format!("manifest backend {other}")),
    }
}

/// `LocalGaussian` needs both clip names. `Legacy` does not call this.
fn local_gaussian_clips<'a>(names: impl IntoIterator<Item = &'a str>) -> Result<(), String> {
    let mut breathe = false;
    let mut point = false;
    for name in names {
        if name == "Breathe" { breathe = true; }
        if name == "Point" { point = true; }
    }
    if breathe && point { Ok(()) } else { Err("manifest clips need Breathe and Point".into()) }
}

impl AvatarActor {
    /// Load from the manifest (assets/avatar_manifest.json). Fails hard on any
    /// fingerprint mismatch; never renders a binding against the wrong mesh.
    /// `ace_omniverse` is a stage bundle and is not a body. `local_gaussian`
    /// also requires clips named `Breathe` and `Point`.
    pub fn load(manifest_path: &Path) -> Result<AvatarActor, String> {
        let dir = manifest_path.parent().unwrap_or(Path::new("."));
        let man: serde_json::Value = serde_json::from_slice(&std::fs::read(manifest_path).map_err(|e| format!("manifest: {e}"))?)
            .map_err(|e| format!("manifest json: {e}"))?;
        let backend = manifest_backend(&man)?;
        // The peer opens an ACE bundle. This loader never skins one.
        if backend == Backend::Ace {
            return Err("ace stage bundle".into());
        }
        let glb = glb::Glb::load(&dir.join(man["asset"].as_str().ok_or("manifest.asset")?))?;
        let mesh = ProxyMesh::from_glb(&glb)?;
        let rig = Rig::from_glb(&glb)?;
        let bind_bytes = std::fs::read(dir.join(man["splatbind"].as_str().ok_or("manifest.splatbind")?)).map_err(|e| format!("splatbind: {e}"))?;
        let binding = SplatBinding::parse(&bind_bytes)?;
        binding.validate(&mesh.rest, &mesh.indices)?;
        let recon = Reconstructor::new(&mesh, &binding);
        let appearance = appearance::Appearance::from_mesh(&mesh, &rig, &binding);
        let axis = man["jaw_axis"].as_array().map(|a| [0, 1, 2].map(|i| a[i].as_f64().unwrap_or(0.) as f32)).unwrap_or([1., 0., 0.]);
        let point_joints: Vec<usize> = aim::ARM_JOINTS.iter().filter_map(|n| rig.joint(n)).collect();
        if rig.clip("Point").is_some() && point_joints.len() != aim::ARM_JOINTS.len() {
            eprintln!(
                "[avatar] Point is loaded but only {} of {} arm joints were found",
                point_joints.len(),
                aim::ARM_JOINTS.len()
            );
        }
        if backend == Backend::LocalGaussian {
            local_gaussian_clips(rig.clips.iter().map(|c| c.name.as_str()))?;
        }
        let mut a = AvatarActor {
            jaw_joint: man["jaw_joint"].as_str().and_then(|n| rig.joint(n)),
            jaw_axis: axis,
            jaw_max_rad: (man["jaw_max_open_deg"].as_f64().unwrap_or(25.0) as f32).to_radians(),
            ground_offset: man["ground_offset_y"].as_f64().unwrap_or(0.0) as f32,
            mesh, rig, binding, recon, appearance,
            face: FaceFrame::default(),
            root: RootState { pos: [0.; 3], yaw: 0. },
            clip: None, clip_time: 0., clip_loop: true, walk_target: None,
            demo_motion: true, time: 0.,
            speech: crate::speech::Speaker::new(crate::speech::SpeechConfig::from_env()),
            visible: true, autoload: true, bound_presence: None,
            talking: false,
            speech_ended: false,
            aim: aim::AimSpring::default(),
            yaw_aim: aim::AimSpring::default(),
            gesture: aim::GestureClock::default(),
            gesture_cmd: (0.0, 0.0),
            point_joints,
            posed_verts: vec![], posed: vec![], stats: DeformStats::default(),
            skin_world: Vec::new(), skin_mats: Vec::new(), gpu_scratch: Vec::new(),
        };
        a.play("idle", true);
        a.evaluate();
        Ok(a)
    }

    /// Presence-scoped commands only reach the presence that owns the body.
    /// `None` is the debug path and always applies.
    fn accepts(&self, presence_id: &Option<String>) -> bool {
        match presence_id {
            None => true,
            Some(id) => self.bound_presence.as_deref() == Some(id.as_str()),
        }
    }

    #[cfg(test)]
    pub fn audio_playing_for_test(&mut self) -> bool { self.speech.audio_running() }

    pub fn splat_count(&self) -> usize { self.binding.records.len() }
    pub fn play(&mut self, clip: &str, looping: bool) {
        if self.rig.clip(clip).is_some() && (self.clip.as_deref() != Some(clip)) {
            self.clip = Some(clip.to_string());
            self.clip_time = 0.;
        }
        self.clip_loop = looping;
    }
    pub fn rest(&mut self) { self.clip = None; }
    pub fn set_clip_time(&mut self, t: f32) { self.clip_time = t; }
    pub fn set_face(&mut self, f: FaceFrame) { self.face = f; }
    pub fn walk_to(&mut self, x: f32, z: f32) { self.walk_target = Some([x, z]); }

    pub fn apply_command(&mut self, cmd: AvatarCommand) {
        match cmd {
            AvatarCommand::Bind { presence_id } => {
                self.speech.stop();
                self.bound_presence = Some(presence_id);
                self.visible = true;
                self.demo_motion = false;
                self.walk_target = None;
                self.root = RootState { pos: [0.; 3], yaw: 0. };
                self.rest();
                self.aim.reset();
                self.yaw_aim.reset();
                self.gesture.reset();
                self.talking = false;
                self.face = FaceFrame::default();
            }
            AvatarCommand::Unbind { presence_id } => {
                if self.bound_presence.as_deref() == Some(presence_id.as_str()) {
                    self.speech.stop();
                    self.face = FaceFrame::default();
                    self.bound_presence = None;
                    self.visible = self.autoload;
                    self.demo_motion = self.autoload;
                    self.aim.reset();
                    self.yaw_aim.reset();
                    self.gesture.reset();
                    self.talking = false;
                }
            }
            AvatarCommand::Speak { presence_id, text } => {
                if !self.accepts(&presence_id) { return; }
                self.demo_motion = false;
                self.face = FaceFrame::default();
                if let Err(e) = self.speech.speak(&text) { eprintln!("[speech] {e}"); }
            }
            AvatarCommand::StopSpeech { presence_id } => {
                if !self.accepts(&presence_id) { return; }
                self.speech.stop();
                self.face = FaceFrame::default();
            }
            AvatarCommand::Rest => {
                self.speech.stop();
                self.demo_motion = false;
                self.rest();
                self.walk_target = None;
                self.root.yaw = 0.0;
                self.aim.reset();
                self.yaw_aim.reset();
                self.gesture.reset();
                self.talking = false;
                self.face = FaceFrame::default();
            }
            AvatarCommand::Face { jaw_open, morph_index, morph_weight } => {
                self.speech.stop(); // manual face control wins over speech
                self.demo_motion = false;
                let mut morphs = vec![0.0; self.mesh.morph_names.len()];
                if let Some(i) = morph_index {
                    if let Some(slot) = morphs.get_mut(i as usize) {
                        *slot = morph_weight;
                    }
                }
                self.face = FaceFrame { jaw_open, morphs };
            }
            AvatarCommand::Walk { x, z } => {
                self.demo_motion = false;
                self.walk_to(x, z);
            }
        }
    }

    /// Advance clock and locomotion by dt seconds.
    pub fn advance(&mut self, dt: f32) {
        self.time += dt;
        self.clip_time += dt;
        if let Some([tx, tz]) = self.walk_target {
            let (dx, dz) = (tx - self.root.pos[0], tz - self.root.pos[2]);
            let dist = (dx * dx + dz * dz).sqrt();
            if dist < 0.05 {
                self.walk_target = None;
                self.play("idle", true);
            } else {
                let want = dx.atan2(dz); // yaw 0 faces +Z
                let mut d = (want - self.root.yaw + std::f32::consts::PI).rem_euclid(2. * std::f32::consts::PI) - std::f32::consts::PI;
                d = d.clamp(-3.0 * dt, 3.0 * dt);
                self.root.yaw += d;
                self.play("walk", true);
                let step = (1.2 * dt).min(dist);
                self.root.pos[0] += self.root.yaw.sin() * step;
                self.root.pos[2] += self.root.yaw.cos() * step;
            }
        }
        match self.speech.poll(&self.mesh.morph_names) {
            crate::speech::SpeechPoll::Active(f) => {
                self.demo_motion = false;
                self.face = f;
                self.talking = true;
            }
            crate::speech::SpeechPoll::Finished => {
                self.face = FaceFrame::default();
                self.talking = false;
                // A replacement utterance is already on the board. Only a real
                // ending (phase idle) drops a mark that lives with the voice.
                let view = self.speech.board().json();
                let phase = view.get("phase").and_then(|p| p.as_str()).unwrap_or("idle");
                self.speech_ended = phase == "idle";
            }
            crate::speech::SpeechPoll::Idle => self.talking = false,
        }
        if self.demo_motion {
            if self.walk_target.is_none() {
                self.root.yaw = 0.45 * (self.time * 0.7).sin();
            }
            self.face.jaw_open = 0.5 + 0.5 * (self.time * 1.7).sin();
        }
    }

    /// Camera for the layer. The disc center is the upper chest, and the aim
    /// uses that center. Focal length tracks the layer edge, so a larger
    /// surface is a larger figure.
    pub fn layer_camera(width: f32, height: f32, frame: u32) -> ProjectionUniformsGpu {
        let focal = width.max(height) * FOCAL_PER_EDGE;
        ProjectionUniformsGpu::new(
            body_camera_dq(),
            [focal, focal],
            [width * 0.5, height * 0.5],
            [width, height],
            0.022,
            0,
            frame,
        )
    }

    /// True once, on the tick an utterance ends.
    pub fn take_speech_ended(&mut self) -> bool {
        let ended = self.speech_ended;
        self.speech_ended = false;
        ended
    }

    /// Aim the two springs. `highlight` is the mark still on screen for the
    /// presence that owns the body, not the box left behind after it fades.
    /// Demo sway keeps the yaw when `demo_motion` is set; the caller skips this.
    ///
    /// Talking with a mark waves between the ends of the corner arc, after a
    /// hold in the middle, and the body turns with that wave. Talking with no
    /// mark takes the arms to frame 20 (her left hand) and back, and yaws the
    /// body only a couple of degrees toward that hand. Otherwise both springs
    /// ease back to 0. A new mode or a new rect restarts the wave clock and
    /// leaves the springs to travel from where they are.
    pub fn steer(
        &mut self,
        dt: f32,
        highlight: Option<crate::highlight::UvBox>,
        figure: (f32, f32),
        screen: (f32, f32),
    ) {
        let mark = highlight.filter(|_| screen.0 > 1.0 && screen.1 > 1.0);
        let mode = if !self.talking {
            aim::GestureMode::Rest
        } else if let Some(b) = mark {
            aim::GestureMode::Wave([b.u.to_bits(), b.v.to_bits(), b.w.to_bits(), b.h.to_bits()])
        } else {
            aim::GestureMode::Talk
        };
        let t = self.gesture.sample(mode, dt);
        let (commanded, yaw_cmd) = match mark {
            Some(b) if self.talking => {
                let corners = aim::box_corners(b.u, b.v, b.w, b.h, screen.0, screen.1);
                let (start, end) = aim::wave_endpoints(figure.0, figure.1, corners);
                let angle = aim::sweep_angle(start, end, t);
                (angle, aim::aim_yaw(angle))
            }
            None if self.talking => (aim::talk_wave(t), aim::talk_yaw(t)),
            _ => (0.0, 0.0),
        };
        self.aim.step(commanded, dt);
        self.yaw_aim.step(yaw_cmd, dt);
        self.root.yaw = self.yaw_aim.theta;
        self.gesture_cmd = (commanded, yaw_cmd);
    }

    /// The command `steer` stored, before the springs. Demo sway reports rest.
    pub fn stage_gesture(&self) -> (f32, f32) {
        if self.demo_motion { (0.0, 0.0) } else { self.gesture_cmd }
    }

    /// Breath, with `Point`'s arms at the current aim. Theta 0 is the low pose,
    /// which is the rest while she is not gesturing. A walk clip, if one is
    /// actually playing, still wins.
    fn skeleton_pose(&self) -> rig::Pose {
        if self.walk_target.is_some() {
            if let Some(c) = self.clip.as_deref().and_then(|n| self.rig.clip(n)) {
                if self.clip.as_deref() == Some("walk") {
                    return self.rig.sample(c, self.clip_time, self.clip_loop);
                }
            }
        }
        let mut pose = match self.rig.clip("Breathe") {
            Some(c) => {
                let rate = c.duration / aim::BREATH_PERIOD_S;
                self.rig.sample(c, self.time * rate, true)
            }
            None => self.rig.rest_pose(),
        };
        if let Some(point) = self.rig.clip("Point") {
            let arms = self.rig.sample(point, aim::point_time(self.aim.theta, point.duration), false);
            for &j in &self.point_joints {
                pose.r[j] = arms.r[j];
            }
        }
        pose
    }

    /// Sample the pose, fold the jaw, and write skin matrices. The GPU expand
    /// uploads those matrices. `evaluate` skins and reconstructs from them.
    pub(crate) fn prepare_skin(&mut self) {
        let mut pose = self.skeleton_pose();
        if let Some(j) = self.jaw_joint {
            let ang = self.face.jaw_open.clamp(0., 1.) * self.jaw_max_rad;
            if ang != 0.0 { pose.r[j] = quat_mul(pose.r[j], quat_axis_angle(self.jaw_axis, ang)); }
        }
        let mut root = mat4_from_trs(
            self.root.pos,
            quat_axis_angle([0., 1., 0.], self.root.yaw + aim::FACING_YAW),
        );
        root[13] -= self.ground_offset; // soles to y = 0
        self.rig.skin_matrices_into(&pose, &root, &mut self.skin_world, &mut self.skin_mats);
    }

    pub(crate) fn skin_matrices(&self) -> &[Mat4] {
        &self.skin_mats
    }

    pub(crate) fn morph_weights(&self) -> &[f32] {
        &self.face.morphs
    }

    pub(crate) fn recon_frames(&self) -> &[deform::Frame] {
        &self.recon.rest_frames
    }

    pub(crate) fn recon_colors(&self) -> &[[f32; 4]] {
        &self.recon.colors
    }

    /// Direct pose for the device check. Does not step the springs.
    pub(crate) fn pose_for_check(&mut self, time: f32, aim_theta: f32, yaw: f32, jaw_open: f32) {
        self.time = time;
        self.aim.theta = aim_theta;
        self.root.yaw = yaw;
        self.face.jaw_open = jaw_open;
    }

    /// Undo `pose_for_check` so the live figure starts from rest.
    pub(crate) fn clear_check_pose(&mut self) {
        self.time = 0.0;
        self.aim.reset();
        self.yaw_aim.reset();
        self.root.yaw = 0.0;
        self.face.jaw_open = 0.0;
    }

    /// Run clip -> face -> FK -> morph/LBS -> barycentric reconstruction.
    pub fn evaluate(&mut self) -> &[GaussianSplat] {
        self.prepare_skin();
        self.mesh.skin(&self.face.morphs, &self.skin_mats, &mut self.posed_verts);
        self.stats = self.recon.reconstruct(&self.binding, &self.mesh.indices, &self.posed_verts, &self.mesh.rest, &mut self.posed);
        &self.posed
    }

    /// Write posed splats into pipeline slots [slot_base, ..), clipped to capacity.
    /// One ranged copy. The records match `write_splat` of each `to_gpu_splat`.
    pub fn upload(&mut self, pipeline: &SplatPipeline, slot_base: u32, owner_id: u32, frame: u32) -> u32 {
        let room = pipeline.capacity().saturating_sub(slot_base) as usize;
        let n = self.posed.len().min(room);
        self.gpu_scratch.clear();
        self.gpu_scratch.reserve(n);
        for s in self.posed.iter().take(n) {
            let mut g = to_gpu_splat(s, None, owner_id, frame, 255);
            g.flags |= FLAG_SOFT_GAUSSIAN_FALLOFF;
            self.gpu_scratch.push(g);
        }
        pipeline.write_splats(slot_base, &self.gpu_scratch);
        n as u32
    }
}
