//! Scripted continuation projected from the session view owner.
//! The world archive writes the receiving view, motion and pending actions together.
use super::*;
use crate::game_logic::mission_scripts::*;
use crate::presentation_frame::camera::continuation::SessionCameraState;
use crate::presentation_frame::waypoint::WaypointMotion;
use generals_presentation::viewport_filter::ViewportFilterContinuation;
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[cfg(test)]
const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_ITEMS: usize = 4096;
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LogicCameraContinuation {
    pending_camera_focus: Option<Vec3>,
    camera_follow_target: Option<ObjectId>,
    camera_tether_play: Option<f32>,
    script_default_camera_pitch: f32,
    script_default_camera_angle: f32,
    script_default_camera_max_height: f32,
    script_camera_freeze_time: bool,
    visual_speed_multiplier: f32,
    script_time_frozen_by_script: bool,
    pending_script_fps_limit: Option<i32>,
    pending_camera_zoom_reset: bool,
    pending_camera_zoom_reset_duration: f32,
    pending_camera_zoom_reset_ease_in: f32,
    pending_camera_zoom_reset_ease_out: f32,
    pending_camera_zoom: Option<CameraZoomRequest>,
    pending_camera_pitch: Option<CameraPitchRequest>,
    pending_camera_rotate: Option<CameraRotateRequest>,
    pending_camera_look_toward: Option<CameraLookTowardWaypointRequest>,
    pending_camera_slave_mode_enable: Option<CameraSlaveModeRequest>,
    pending_camera_slave_mode_disable: bool,
    pending_screen_shakes: Vec<ScreenShakeRequest>,
    pending_camera_add_shakers: Vec<CameraAddShakerRequest>,
    pending_view_guardband: Option<ViewGuardbandRequest>,
    native_view_guardband: [f32; 2],
    pending_camera_bw_mode: Option<CameraBwModeRequest>,
    pending_camera_motion_blur: Vec<CameraMotionBlurRequest>,
    script_skybox_enabled: bool,
    cinematic_letterbox: bool,
    hooks: CameraHookContinuation,
    owned_extras: CameraOwnedExtras,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CameraOwnedExtras {
    filter: Option<ViewportFilterContinuation>,
    pending_focus_previous_target: Option<Vec3>,
    motion: WaypointMotion,
    camera: SessionCameraState,
    target: Vec3,
    path_arrived: bool,
    rotation_registers: crate::presentation_frame::camera::registers::RotationRegistersState,
    rotation_timing: crate::presentation_frame::camera::rotation::RotationTiming,
    follow_snap_immediate: bool,
    constraints: crate::presentation_frame::camera::constraints::CameraConstraints,
    camera_settings: crate::presentation_frame::camera::settings::CameraSettings,
    clip_policy: crate::presentation_frame::camera::clip::CameraClipPolicy,
    shake_policy: crate::presentation_frame::camera::shake_rules::CameraShakePolicy,
}

impl LogicCameraContinuation {
    pub(crate) fn validate_archive(&self) -> Result<(), String> {
        self.validate()
    }

    pub(crate) fn owned_rotation_registers(
        &self,
    ) -> &crate::presentation_frame::camera::registers::RotationRegistersState {
        &self.owned_extras.rotation_registers
    }

    pub(crate) fn owned_rotation_timing(
        &self,
    ) -> crate::presentation_frame::camera::rotation::RotationTiming {
        self.owned_extras.rotation_timing
    }
    pub(crate) fn owned_camera_state(&self) -> &SessionCameraState {
        &self.owned_extras.camera
    }

    pub(crate) fn owned_shake_policy(
        &self,
    ) -> crate::presentation_frame::camera::shake_rules::CameraShakePolicy {
        self.owned_extras.shake_policy
    }
    pub(crate) fn owned_clip_policy(
        &self,
    ) -> crate::presentation_frame::camera::clip::CameraClipPolicy {
        self.owned_extras.clip_policy
    }
    pub(crate) fn owned_camera_settings(
        &self,
    ) -> crate::presentation_frame::camera::settings::CameraSettings {
        self.owned_extras.camera_settings
    }
    pub(crate) fn owned_constraints(
        &self,
    ) -> crate::presentation_frame::camera::constraints::CameraConstraints {
        self.owned_extras.constraints
    }
    pub(crate) fn owned_follow_snap_immediate(&self) -> bool {
        self.owned_extras.follow_snap_immediate
    }

    pub(crate) fn validate_native_projection(
        &self,
        camera: &crate::presentation_frame::camera::SessionCamera,
        target: Vec3,
    ) -> Result<(), String> {
        self.owned_extras
            .camera
            .validate_native_projection(camera)?;
        if self.owned_extras.target.to_array().map(f32::to_bits)
            != target.to_array().map(f32::to_bits)
        {
            return Err("logic/native camera target continuation disagrees".into());
        }
        Ok(())
    }
}

impl GameLogic {
    pub(crate) fn capture_logic_camera_continuation(
        &self,
    ) -> Result<LogicCameraContinuation, String> {
        let camera = SessionCameraState::capture(&self.view.session_view.camera);
        let registers = &self.view.session_view.camera.rotation_registers;
        let state = LogicCameraContinuation {
            pending_camera_focus: self.mission.script_view.pending_camera_focus.clone(),
            camera_follow_target: self.view.session_view.scripted.camera_follow_target.clone(),
            camera_tether_play: self.view.session_view.scripted.camera_tether_play.clone(),
            script_default_camera_pitch: self
                .view.session_view
                .scripted
                .script_default_camera_pitch
                .clone(),
            script_default_camera_angle: self
                .view.session_view
                .scripted
                .script_default_camera_angle
                .clone(),
            script_default_camera_max_height: self
                .view.session_view
                .scripted
                .script_default_camera_max_height
                .clone(),
            script_camera_freeze_time: self.view.session_view.scripted.script_camera_freeze_time,
            visual_speed_multiplier: self.mission.script_view.visual_speed_multiplier.clone(),
            script_time_frozen_by_script: self.mission.script_view.script_time_frozen_by_script.clone(),
            pending_script_fps_limit: self.mission.script_view.pending_script_fps_limit.clone(),
            pending_camera_zoom_reset: self.mission.script_view.pending_camera_zoom_reset.clone(),
            pending_camera_zoom_reset_duration: self.mission.script_view.pending_camera_zoom_reset_duration.clone(),
            pending_camera_zoom_reset_ease_in: self.mission.script_view.pending_camera_zoom_reset_ease_in.clone(),
            pending_camera_zoom_reset_ease_out: self.mission.script_view.pending_camera_zoom_reset_ease_out.clone(),
            pending_camera_zoom: self.mission.script_view.pending_camera_zoom.clone(),
            pending_camera_pitch: self.mission.script_view.pending_camera_pitch.clone(),
            pending_camera_rotate: self.mission.script_view.pending_camera_rotate.clone(),
            pending_camera_look_toward: self.mission.script_view.pending_camera_look_toward.clone(),
            pending_camera_slave_mode_enable: self.mission.script_view.pending_camera_slave_mode_enable.clone(),
            pending_camera_slave_mode_disable: self.mission.script_view.pending_camera_slave_mode_disable.clone(),
            pending_screen_shakes: self.mission.script_view.pending_screen_shakes.clone(),
            pending_camera_add_shakers: self.mission.script_view.pending_camera_add_shakers.clone(),
            pending_view_guardband: self.mission.script_view.pending_view_guardband.clone(),
            native_view_guardband: self.mission.script_view.native_view_guardband.clone(),
            pending_camera_bw_mode: self.mission.script_view.pending_camera_bw_mode.clone(),
            pending_camera_motion_blur: self.mission.script_view.pending_camera_motion_blur.clone(),
            script_skybox_enabled: self.mission.script_hud.script_skybox_enabled.clone(),
            cinematic_letterbox: self.mission.cinematics.cinematic_letterbox.clone(),
            hooks: self.scenario.scripting.mission_scripts.capture_camera_continuation()?,
            owned_extras: CameraOwnedExtras {
                #[cfg(feature = "game_client")]
                filter: Some(self.view.session_view.filter.capture_continuation()),
                #[cfg(not(feature = "game_client"))]
                filter: None,
                pending_focus_previous_target: self.view.session_view.pending_focus_previous_target,
                motion: self.view.session_view.scripted.motion.clone(),
                camera,
                target: self.view.session_view.target,
                path_arrived: self.view.session_view.scripted.path_arrived,
                rotation_registers: registers.capture(),
                rotation_timing: self.view.session_view.camera.rotation,
                follow_snap_immediate: self.view.session_view.camera.camera_follow_snap_immediate,
                constraints: self.view.session_view.camera.constraints,
                camera_settings: self.view.session_view.camera.settings,
                clip_policy: self.view.session_view.camera.clip_policy,
                shake_policy: self.view.session_view.camera.shake_policy,
            },
        };
        state.validate()?;
        Ok(state)
    }

    #[cfg(test)]
    pub(crate) fn capture_camera_continuation(&self) -> Result<Vec<u8>, String> {
        generals_save::codec::encode(&self.capture_logic_camera_continuation()?)
            .map_err(|error| error.to_string())
    }

    #[cfg(test)]
    pub(crate) fn decode_camera_continuation(
        bytes: &[u8],
    ) -> Result<LogicCameraContinuation, String> {
        if bytes.len() > MAX_BYTES {
            return Err("camera continuation exceeds 4 MiB".into());
        }
        let state: LogicCameraContinuation =
            generals_save::codec::decode_exact_with_limit::<MAX_BYTES, _>(bytes)
                .map_err(|error| error.to_string())?;
        state.validate()?;
        Ok(state)
    }
    pub(crate) fn admit_camera_continuation(
        &mut self,
        state: LogicCameraContinuation,
    ) -> Result<(), String> {
        // Complete every fallible check before changing any receiving camera field.
        state.validate()?;
        #[cfg(feature = "game_client")]
        {
            self.view.session_view.filter = state
                .owned_extras
                .filter
                .map(game_client::display::view_filter::ViewFilterState::restore_continuation)
                .unwrap_or_default();
        }
        self.view.session_view.pending_focus_previous_target =
            state.owned_extras.pending_focus_previous_target;
        self.mission.script_view.pending_camera_focus = state.pending_camera_focus;
        self.view.session_view.scripted.motion = state.owned_extras.motion;
        self.view.session_view.scripted.path_arrived = state.owned_extras.path_arrived;
        self.view.session_view.target = state.owned_extras.target;
        state
            .owned_extras
            .camera
            .admit(&mut self.view.session_view.camera);
        self.view.session_view.camera.rotation_registers =
            crate::presentation_frame::camera::registers::RotationRegisters::restore(
                state.owned_extras.rotation_registers,
            );
        self.view.session_view.camera.rotation = state.owned_extras.rotation_timing;
        self.view.session_view.camera.camera_follow_snap_immediate =
            state.owned_extras.follow_snap_immediate;
        self.view.session_view.camera.constraints = state.owned_extras.constraints;
        self.view.session_view.camera.settings = state.owned_extras.camera_settings;
        self.view.session_view.camera.shake_policy = state.owned_extras.shake_policy;
        self.view.session_view.camera.clip_policy = state.owned_extras.clip_policy;
        self.view.session_view.scripted.camera_follow_target = state.camera_follow_target;
        self.view.session_view.scripted.camera_tether_play = state.camera_tether_play;
        self.view.session_view.scripted.script_default_camera_pitch = state.script_default_camera_pitch;
        self.view.session_view.scripted.script_default_camera_angle = state.script_default_camera_angle;
        self.view.session_view.scripted.script_default_camera_max_height =
            state.script_default_camera_max_height;
        self.view.session_view.scripted.script_camera_freeze_time = state.script_camera_freeze_time;
        self.mission.script_view.visual_speed_multiplier = state.visual_speed_multiplier;
        self.mission.script_view.script_time_frozen_by_script = state.script_time_frozen_by_script;
        self.mission.script_view.pending_script_fps_limit = state.pending_script_fps_limit;
        self.mission.script_view.pending_camera_zoom_reset = state.pending_camera_zoom_reset;
        self.mission.script_view.pending_camera_zoom_reset_duration = state.pending_camera_zoom_reset_duration;
        self.mission.script_view.pending_camera_zoom_reset_ease_in = state.pending_camera_zoom_reset_ease_in;
        self.mission.script_view.pending_camera_zoom_reset_ease_out = state.pending_camera_zoom_reset_ease_out;
        self.mission.script_view.pending_camera_zoom = state.pending_camera_zoom;
        self.mission.script_view.pending_camera_pitch = state.pending_camera_pitch;
        self.mission.script_view.pending_camera_rotate = state.pending_camera_rotate;
        self.mission.script_view.pending_camera_look_toward = state.pending_camera_look_toward;
        self.mission.script_view.pending_camera_slave_mode_enable = state.pending_camera_slave_mode_enable;
        self.mission.script_view.pending_camera_slave_mode_disable = state.pending_camera_slave_mode_disable;
        self.mission.script_view.pending_screen_shakes = state.pending_screen_shakes;
        self.mission.script_view.pending_camera_add_shakers = state.pending_camera_add_shakers;
        self.mission.script_view.pending_view_guardband = state.pending_view_guardband;
        self.mission.script_view.native_view_guardband = state.native_view_guardband;
        self.mission.script_view.pending_camera_bw_mode = state.pending_camera_bw_mode;
        self.mission.script_view.pending_camera_motion_blur = state.pending_camera_motion_blur;
        self.mission.script_hud.script_skybox_enabled = state.script_skybox_enabled;
        self.mission.cinematics.cinematic_letterbox = state.cinematic_letterbox;
        self.scenario.scripting.mission_scripts.admit_camera_continuation(state.hooks);
        Ok(())
    }
}

#[path = "camera_continuation/validation.rs"]
mod validation;
use validation::ValidateCamera;

#[cfg(test)]
#[path = "camera_continuation_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "camera_continuation/record_tests.rs"]
mod record_tests;

#[cfg(all(test, feature = "game_client"))]
#[path = "camera_continuation/filter_owner_tests.rs"]
mod filter_owner_tests;
