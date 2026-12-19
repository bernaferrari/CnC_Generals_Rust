//! Tactical camera startup placement, constraint bounds, orbit/FX pose,
//! scripted camera motion/shakers, look-at, and script FPS frame pacing.

use std::f32::consts::{PI, TAU};
use std::sync::Arc;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use std::time::Duration;

#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

use glam::{Mat4, Vec2, Vec3};

use super::super::camera_height::CameraHeight;
use super::super::camera_motion;
use super::super::{
    CameraAddShakerRequest, CameraLookTowardWaypointRequest, CameraPitchRequest,
    CameraRotateRequest, CnCGameEngine, ScriptCameraShaker,
};
use super::roster_admission::admitted_human_camera_start;
use crate::presentation_frame::camera::constraints::ConstraintBounds;
use crate::presentation_frame::camera::pose::{
    camera_fx_pose, camera_orbit_pose, camera_orbit_view,
};
use crate::presentation_frame::camera::viewport::TacticalViewport;

pub(in crate::cnc_game_engine) use crate::presentation_frame::camera::shaker::script_camera_shaker_rotations;

/// C++ `W3DView.cpp:3097-3212` — union a scripted look into `m_cameraConstraint`.
/// Live stores `(lo_x, hi_x, lo_z, hi_z)` in Y-up (C++ Y -> live Z).
#[cfg(test)]
pub(super) fn widen_scripted_camera_constraint(
    current: Option<(f32, f32, f32, f32)>,
    look_x: f32,
    look_z: f32,
) -> (f32, f32, f32, f32) {
    match current {
        Some((lo_x, hi_x, lo_z, hi_z)) => (
            lo_x.min(look_x),
            hi_x.max(look_x),
            lo_z.min(look_z),
            hi_z.max(look_z),
        ),
        None => (look_x, look_x, look_z, look_z),
    }
}

#[cfg(test)]
pub(super) fn apply_scripted_camera_constraint_widen(
    lo_x: f32,
    hi_x: f32,
    lo_z: f32,
    hi_z: f32,
    widen: Option<(f32, f32, f32, f32)>,
) -> (f32, f32, f32, f32) {
    let Some((wlo_x, whi_x, wlo_z, whi_z)) = widen else {
        return (lo_x, hi_x, lo_z, hi_z);
    };
    (
        lo_x.min(wlo_x),
        hi_x.max(whi_x),
        lo_z.min(wlo_z),
        hi_z.max(whi_z),
    )
}

pub(in crate::cnc_game_engine) fn constrain_camera_target_to_map(
    position: Vec3,
    world_min: Vec3,
    world_max: Vec3,
    inset: f32,
    scripted_widen: Option<(f32, f32, f32, f32)>,
) -> Vec3 {
    ConstraintBounds::for_map(world_min, world_max, inset)
        .widen(scripted_widen)
        .constrain(position)
}

pub(in crate::cnc_game_engine) fn native_camera_constraint_inset(
    camera: &CameraHeight,
    view: Mat4,
    projection: Mat4,
    viewport: TacticalViewport,
) -> f32 {
    // C++ calcCameraConstraints uses m_groundLevel, not View::m_pos.z.
    viewport.constraint_inset(view, projection, camera.basis().ground_level())
}

impl CnCGameEngine {
    pub(super) fn initialize_startup_camera_for_loaded_map(&mut self, is_challenge_session: bool) {
        // The admitted GameInfo retains the original local slot even when
        // replay installs a separate synthetic local observer.
        let human_start = admitted_human_camera_start(&self.game_logic).or_else(|| {
            is_challenge_session
                .then(|| self.game_logic.get_player(self.current_player_id))
                .flatten()
                .filter(|player| player.is_human)
                .map(|player| player.start_position)
        });
        let player_start = human_start
            .and_then(|start| u32::try_from(start).ok())
            .and_then(|index| {
                self.game_logic
                    .cached_player_start_waypoints()?
                    .into_iter()
                    .find(|(candidate, _, _)| *candidate == index)
                    .map(|(_, position, _)| Vec2::new(position.x, position.y))
            });
        let startup_camera_defaults = Self::startup_camera_defaults_for(&self.game_logic);
        // Wave 458: prefer pipeline presentation freeze; live GameLogic only if missing.
        let startup_camera_presentation = self
            .render_pipeline
            .presentation_frame()
            .or(self.last_presentation_frame.as_deref());
        // Wave 540/552: prefer presentation fow_shell_bypass when freeze present.
        let in_shell_camera = self.shell_bypass_from_presentation(startup_camera_presentation);
        let start_waypoint = (!in_shell_camera).then(|| {
            Self::match_start_camera_waypoint(
                human_start.is_some(),
                player_start,
                startup_camera_presentation
                    .and_then(|frame| frame.world_env.initial_camera_position),
            )
        });
        Self::initialize_match_start_camera(
            &mut self.game_logic.session_view,
            in_shell_camera,
            self.current_player_id,
            startup_camera_defaults,
            startup_camera_presentation,
            start_waypoint,
        );
        // W3DView::setCameraTransform calculates camera constraints when
        // lookAt/setZoomToDefault builds the initial pose. Apply that same
        // viewport inset before the first player scroll.
        if let Err(error) = self.set_native_camera_transform() {
            log::error!("camera transform: {error}");
        }
        let clamped_target = self.clamp_to_world_bounds(self.game_logic.session_view.target);
        if clamped_target != self.game_logic.session_view.target {
            self.game_logic.session_view.target = clamped_target;
            if let Err(error) = self.set_native_camera_transform() {
                log::error!("camera transform: {error}");
            }
        }
    }

    /// C++ `W3DView::pitchCamera` writes `m_FXPitch`, not orbit pitch radians.
    #[cfg(test)]
    pub(super) fn script_pitch_is_fx_pitch(pitch: f32) -> f32 {
        if pitch.is_finite() { pitch } else { 1.0 }
    }

    /// Actual receiving View dimensions; never recomputed from a fraction.
    pub(in crate::cnc_game_engine) fn tactical_viewport_size(&self) -> (f32, f32) {
        let (width, height) = self.game_logic.session_view.camera.viewport.size();
        (width as f32, height as f32)
    }

    pub(in crate::cnc_game_engine) fn tactical_viewport_origin(&self) -> (f32, f32) {
        let (x, y) = self.game_logic.session_view.camera.viewport.origin();
        (x as f32, y as f32)
    }

    pub(in crate::cnc_game_engine) fn rebuild_tactical_projection(&mut self) {
        self.game_logic.session_view.camera.rebuild_projection();
    }

    #[allow(dead_code)]
    pub(super) fn parabolic_ease(param: f32, ease_in_time: f32, ease_out_time: f32) -> f32 {
        camera_motion::parabolic_ease(param, ease_in_time, ease_out_time)
    }

    /// The same source pose feeds rendering and transform-shaker observation.
    fn native_camera_base_pose(&self) -> (Vec3, Vec3) {
        camera_orbit_pose(
            &self.game_logic.session_view.camera.native_camera,
            self.game_logic.session_view.target,
            self.game_logic
                .session_view
                .camera
                .displayed_shake(self.game_logic.session_view.impulse.offset),
            self.game_logic.session_view.camera.camera_zoom,
            self.game_logic.session_view.camera.camera_pitch_radians,
            self.game_logic.session_view.camera.camera_yaw_radians,
            self.game_logic.session_view.camera.camera_fx_pitch,
            self.game_logic.session_view.camera.constraint_bounds(),
        )
    }

    pub(in crate::cnc_game_engine) fn apply_camera_orbit_transform(&mut self) {
        if self
            .game_logic
            .session_view
            .camera
            .camera_slave_mode
            .is_some()
        {
            return;
        }
        let (source, look) = self.native_camera_base_pose();
        self.game_logic.session_view.camera.camera_position = source;
        self.game_logic.session_view.camera.view_matrix = camera_orbit_view(
            source,
            look,
            self.game_logic
                .session_view
                .camera
                .displayed_shake(self.game_logic.session_view.camera.camera_shake_rotation),
        );
    }

    /// C++ `W3DView::buildCameraTransform` FXPitch (W3DView.cpp:362-381).
    #[allow(dead_code)]
    pub(super) fn camera_fx_adjusted_eye_and_look(&self, source: Vec3, look: Vec3) -> (Vec3, Vec3) {
        camera_fx_pose(
            source,
            look,
            self.game_logic.session_view.camera.camera_fx_pitch,
        )
    }

    /// Catch camera mutations that arrived outside `update_camera` (minimap,
    /// selection hotkeys, script request drain).
    pub(in crate::cnc_game_engine) fn camera_transform_needs_rebuild(&self) -> bool {
        let expected = self.native_camera_base_pose().0;
        !expected.is_finite()
            || !self
                .game_logic
                .session_view
                .camera
                .camera_position
                .is_finite()
            || (self.game_logic.session_view.camera.camera_position - expected).length_squared()
                > 1.0e-6
    }

    pub(in crate::cnc_game_engine) fn sync_orbit_from_camera_transform(&mut self) {
        // Native v18 supplies a completed eye, not an unzoomed basis. Recover
        // angles against this map's existing basis; never absorb zoom/shake.
        if let Some(pitch) = self
            .game_logic
            .session_view
            .camera
            .native_camera
            .basis()
            .pitch_from_pose(
                self.game_logic.session_view.target,
                self.game_logic.session_view.camera.camera_position,
                self.game_logic.session_view.camera.camera_zoom,
                self.game_logic.session_view.camera.camera_yaw_radians,
            )
        {
            self.game_logic.session_view.camera.camera_pitch_radians = pitch;
        }

        self.game_logic.session_view.camera.camera_pitch_target = None;
        self.game_logic.session_view.camera.camera_pitch_start =
            self.game_logic.session_view.camera.camera_pitch_radians;
        self.game_logic.session_view.camera.camera_pitch_duration = 0.0;
        self.game_logic.session_view.camera.camera_pitch_frame = 0;
        self.game_logic.session_view.camera.camera_pitch_ease_in = 0.0;
        self.game_logic.session_view.camera.camera_pitch_ease_out = 0.0;

        self.game_logic
            .session_view
            .camera
            .rotation_registers
            .finish();
        // Positional View restore cancels activity; rcInfo timing and its
        // persistent union payload are not part of original View::xfer.
        if let Err(error) = self.set_native_camera_transform() {
            log::error!("camera transform: {error}");
        }
    }

    #[allow(dead_code)]
    pub(super) fn apply_script_camera_pitch_request(&mut self, request: CameraPitchRequest) {
        self.game_logic.session_view.camera.install_pitch(
            request.pitch,
            request.duration_seconds,
            request.ease_in_seconds,
            request.ease_out_seconds,
        );
    }

    #[allow(dead_code)]
    pub(super) fn apply_script_camera_rotate_request(&mut self, request: CameraRotateRequest) {
        self.game_logic.session_view.install_rotate(
            request.rotations,
            request.duration_seconds,
            request.ease_in_seconds,
            request.ease_out_seconds,
            self.game_logic.visual_speed_multiplier(),
        );
    }

    /// Wave 568/907/910: presentation freeze owns script FPS residual when present.
    pub(in crate::cnc_game_engine) fn apply_ingame_script_fps_limit_residual(&mut self) {
        if let Some(fps) = self
            .last_presentation_frame
            .as_ref()
            .and_then(|p| p.script_fps_limit)
        {
            self.apply_script_fps_limit_request(fps);
        }
    }

    /// Wave 568/900: shell freeze owns FPS residual only when `fow_shell_bypass` affirms it.
    pub(in crate::cnc_game_engine) fn apply_shell_script_fps_limit_residual(&mut self) {
        if let Some(fps) = self
            .last_presentation_frame
            .as_ref()
            .filter(|p| p.fow_shell_bypass)
            .and_then(|p| p.script_fps_limit)
        {
            self.apply_script_fps_limit_request(fps);
        }
    }

    fn apply_script_fps_limit_request(&mut self, fps: i32) {
        self.fps_limiter.apply_script(fps);
    }

    pub(in crate::cnc_game_engine) fn effective_fps_limit_for_frame(
        fps_limiter_enabled: bool,
        fps_limiter_rate: i32,
        visual_speed_multiplier: f32,
        script_time_fast: bool,
        tivo_fast_mode: bool,
        in_replay_game: bool,
    ) -> Option<i32> {
        // C++ parity: skip frame limiting when tactical time multiplier is above normal.
        if visual_speed_multiplier > 1.0 || script_time_fast {
            return None;
        }
        if !fps_limiter_enabled {
            return None;
        }
        // C++ parity: TiVO fast mode disables frame limiting for replay playback.
        if tivo_fast_mode && in_replay_game {
            return None;
        }
        Some(fps_limiter_rate)
    }

    pub(in crate::cnc_game_engine) fn apply_script_frame_limit(&mut self) {
        // Multi-instance hosts and paced windowed play manage their own cadence.
        if self.fixed_logic_step.is_some() || self.render_limit.paced() {
            self.fps_limiter_last_tick = None;
            return;
        }
        let visual_speed = self.presentation_or_boot_visual_speed();
        let in_replay = self.presentation_or_boot_in_replay_game();

        let Some(max_fps) = Self::effective_fps_limit_for_frame(
            self.fps_limiter.enabled(),
            self.fps_limiter.rate(),
            visual_speed,
            self.script_time_fast(),
            self.replay_fast_forward,
            in_replay,
        ) else {
            self.fps_limiter_last_tick = None;
            return;
        };

        // Only positive rates have a portable Rust duration.
        if max_fps <= 0 {
            self.fps_limiter_last_tick = None;
            return;
        }

        // Mirrors C++ GameEngine::execute frame pacing: (1000 / fps) - 1, Sleep(0) loop.
        let limit_ms = (1000.0 / max_fps as f32 - 1.0).max(0.0);
        if limit_ms <= 0.0 {
            self.fps_limiter_last_tick = Some(Instant::now());
            return;
        }

        // Browsers use the same FPS policy in the window event loop. Blocking
        // the main thread here would panic on wasm32-unknown-unknown.
        #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
        {
            let limit = Duration::from_millis(limit_ms as u64);
            if let Some(previous) = self.fps_limiter_last_tick {
                let now = Instant::now();
                if now.duration_since(previous) < limit {
                    let remaining = limit - now.duration_since(previous);
                    if remaining > Duration::ZERO {
                        std::thread::sleep(remaining);
                    }
                }
            }
        }
        self.fps_limiter_last_tick = Some(Instant::now());
    }

    pub(in crate::cnc_game_engine) fn enqueue_script_screen_shake(&mut self, intensity: i32) {
        self.game_logic.admit_script_screen_shake(intensity);
    }

    pub(in crate::cnc_game_engine) fn enqueue_script_camera_shaker(
        &mut self,
        request: CameraAddShakerRequest,
    ) {
        if !request.position.is_finite()
            || !request.amplitude.is_finite()
            || !request.duration_seconds.is_finite()
            || !request.radius.is_finite()
        {
            return;
        }
        if request.duration_seconds <= 0.0 || request.radius <= 0.0 || request.amplitude <= 0.0 {
            return;
        }

        self.game_logic
            .session_view
            .camera
            .script_camera_shakers
            .push(ScriptCameraShaker::new(
                request.position,
                request.radius,
                request.duration_seconds,
                request.amplitude,
            ));
    }

    pub(in crate::cnc_game_engine) fn update_script_camera_shake(&mut self) -> bool {
        let previous_offset = self.game_logic.session_view.impulse.offset;
        self.game_logic.session_view.advance_impulse();
        (self.game_logic.session_view.impulse.offset - previous_offset).length_squared() > 0.000001
    }

    #[allow(dead_code)]
    pub(super) fn normalize_signed_angle(mut angle: f32) -> f32 {
        while angle > PI {
            angle -= TAU;
        }
        while angle < -PI {
            angle += TAU;
        }
        angle
    }

    #[allow(dead_code)]
    pub(super) fn apply_camera_look_toward_request(
        &mut self,
        request: CameraLookTowardWaypointRequest,
    ) {
        let _ = self.game_logic.session_view.install_look_toward(
            self.game_logic.session_view.target,
            request.position,
            request.duration_seconds,
            request.ease_in_seconds,
            request.ease_out_seconds,
            request.reverse_rotation,
            self.game_logic.visual_speed_multiplier(),
        );
    }

    /// LookAt uses the receiving terrain before the source transform operation.
    #[allow(dead_code)]
    pub(super) fn center_camera_on(&mut self, world_pos: Vec3) {
        self.host_center_camera_on_impl(world_pos);
    }

    /// C++ player `W3DView::lookAt` — cancel scripted rotate/path then snap.
    pub(in crate::cnc_game_engine) fn host_player_look_at(&mut self, world_pos: Vec3) {
        self.cancel_scripted_camera_from_player_look_at();
        self.host_center_camera_on_impl(world_pos);
    }

    /// Presentation-frozen ground height under `world_pos`.
    pub(in crate::cnc_game_engine) fn sample_presentation_height_under(
        &self,
        world_pos: Vec3,
    ) -> f32 {
        if let Some(pres) = self
            .render_pipeline
            .presentation_frame()
            .or(self.last_presentation_frame.as_deref())
        {
            pres.world_env
                .sample_height(world_pos.x, world_pos.z)
                .unwrap_or(self.game_logic.session_view.target.y)
        } else {
            self.game_logic.session_view.target.y
        }
    }

    #[allow(dead_code)]
    pub(super) fn host_center_camera_on(&mut self, world_pos: Vec3) {
        self.host_center_camera_on_impl(world_pos);
    }

    fn host_center_camera_on_impl(&mut self, world_pos: Vec3) {
        // LookAt samples the raw requested position and current receiving ray.
        // Constraint calculation/clamping belongs only to setCameraTransform.
        let terrain_owner = Arc::clone(self.game_logic.world_services.terrain());
        let target = match terrain_owner.read() {
            Ok(terrain) => crate::presentation_frame::receiving_look_at_target(
                world_pos,
                &self.game_logic.session_view.camera,
                terrain.height_map(),
            ),
            Err(_) => Err("receiving LookAt terrain poisoned".into()),
        };
        match target {
            Ok(target) => {
                self.game_logic.session_view.target = target;
                if let Err(error) = self.set_native_camera_transform() {
                    log::error!("receiving LookAt transform: {error}");
                }
            }
            Err(error) => log::error!("receiving LookAt: {error}"),
        }
    }

    pub(super) fn clamp_to_world_bounds(&self, position: Vec3) -> Vec3 {
        self.game_logic
            .session_view
            .camera
            .constrain_target_if_cached(position)
    }
}
