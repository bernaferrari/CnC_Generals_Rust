use super::*;
pub(super) trait ValidateCamera {
    fn validate(&self) -> Result<(), String>;
}
impl ValidateCamera for f32 {
    fn validate(&self) -> Result<(), String> {
        if self.is_finite() {
            Ok(())
        } else {
            Err("nonfinite camera continuation value".into())
        }
    }
}
impl ValidateCamera for Vec3 {
    fn validate(&self) -> Result<(), String> {
        if self.is_finite() {
            Ok(())
        } else {
            Err("nonfinite camera position".into())
        }
    }
}
impl ValidateCamera for String {
    fn validate(&self) -> Result<(), String> {
        if self.len() <= MAX_ITEMS {
            Ok(())
        } else {
            Err("camera string too long".into())
        }
    }
}
impl<T: ValidateCamera> ValidateCamera for Option<T> {
    fn validate(&self) -> Result<(), String> {
        if let Some(v) = self {
            v.validate()?;
        }
        Ok(())
    }
}
impl<T: ValidateCamera> ValidateCamera for Vec<T> {
    fn validate(&self) -> Result<(), String> {
        if self.len() > MAX_ITEMS {
            return Err("camera queue too long".into());
        }
        for v in self {
            v.validate()?;
        }
        Ok(())
    }
}
impl<T: ValidateCamera, const N: usize> ValidateCamera for [T; N] {
    fn validate(&self) -> Result<(), String> {
        for v in self {
            v.validate()?;
        }
        Ok(())
    }
}
macro_rules! scalar {($($t:ty),*)=>{$(impl ValidateCamera for $t{fn validate(&self)->Result<(),String>{Ok(())}})*};}
scalar!(bool, u32, i32, usize, (), ObjectId);
impl ValidateCamera for LogicCameraContinuation {
    fn validate(&self) -> Result<(), String> {
        let view = &self.owned_extras;
        view.camera.validate()?;
        view.target.validate()?;
        view.rotation_registers.validate_timing(view.rotation_timing)?;
        view.camera.validate_rotation_observation(view.rotation_timing)?;
        view.camera.validate_register_observation(&view.rotation_registers)?;
        view.constraints.validate()?;
        view.shake_policy.validate()?;
        view.camera_settings.validate()?;
        view.pending_focus_previous_target.validate()?;
        view.motion.validate()?;
        if let Some(filter) = &self.owned_extras.filter {
            filter.validate()?;
            #[cfg(not(feature = "game_client"))]
            return Err("saved camera filter requires the GameClient feature".into());
        }
        self.pending_camera_focus.validate()?;
        self.camera_follow_target.validate()?;
        self.camera_tether_play.validate()?;
        self.script_default_camera_pitch.validate()?;
        self.script_default_camera_angle.validate()?;
        self.script_default_camera_max_height.validate()?;
        self.script_camera_freeze_time.validate()?;
        self.visual_speed_multiplier.validate()?;
        self.script_time_frozen_by_script.validate()?;
        self.pending_script_fps_limit.validate()?;
        self.pending_camera_zoom_reset.validate()?;
        self.pending_camera_zoom_reset_duration.validate()?;
        self.pending_camera_zoom_reset_ease_in.validate()?;
        self.pending_camera_zoom_reset_ease_out.validate()?;
        self.pending_camera_zoom.validate()?;
        self.pending_camera_pitch.validate()?;
        self.pending_camera_rotate.validate()?;
        self.pending_camera_look_toward.validate()?;
        self.pending_camera_slave_mode_enable.validate()?;
        self.pending_camera_slave_mode_disable.validate()?;
        self.pending_screen_shakes.validate()?;
        self.pending_camera_add_shakers.validate()?;
        self.pending_view_guardband.validate()?;
        self.native_view_guardband.validate()?;
        self.pending_camera_bw_mode.validate()?;
        self.pending_camera_motion_blur.validate()?;
        self.script_skybox_enabled.validate()?;
        self.cinematic_letterbox.validate()?;
        self.hooks.validate()?;
        Ok(())
    }
}
impl ValidateCamera for CameraHookContinuation {
    fn validate(&self) -> Result<(), String> {
        self.camera_moves.validate()?;
        self.camera_follows.validate()?;
        self.camera_tethers.validate()?;
        self.camera_path_moves.validate()?;
        self.camera_move_to.validate()?;
        self.camera_move_to_selection_requests.validate()?;
        self.camera_move_home_requests.validate()?;
        self.camera_resets.validate()?;
        self.camera_zoom_requests.validate()?;
        self.camera_pitch_requests.validate()?;
        self.camera_rotate_requests.validate()?;
        self.camera_mod_final_zoom_requests.validate()?;
        self.camera_mod_final_pitch_requests.validate()?;
        self.camera_mod_freeze_time_requests.validate()?;
        self.camera_mod_freeze_angle_requests.validate()?;
        self.camera_mod_final_speed_multiplier_requests.validate()?;
        self.camera_mod_rolling_average_requests.validate()?;
        self.visual_speed_multiplier_requests.validate()?;
        self.script_freeze_time_requests.validate()?;
        self.set_fps_limit_requests.validate()?;
        self.camera_setup_requests.validate()?;
        self.camera_look_toward_object_requests.validate()?;
        self.camera_look_toward_waypoint_requests.validate()?;
        self.camera_mod_look_toward_requests.validate()?;
        self.camera_mod_final_look_toward_requests.validate()?;
        self.camera_set_default_requests.validate()?;
        self.camera_slave_mode_enable_requests.validate()?;
        self.camera_slave_mode_disable_requests.validate()?;
        self.screen_shake_requests.validate()?;
        self.camera_add_shaker_requests.validate()?;
        self.view_guardband_requests.validate()?;
        self.camera_bw_mode_requests.validate()?;
        self.skybox_enabled_updates.validate()?;
        self.camera_motion_blur_requests.validate()?;
        self.letterbox_events.validate()?;
        self.movement_finished.validate()?;
        Ok(())
    }
}
impl ValidateCamera for CameraAddShakerRequest {
    fn validate(&self) -> Result<(), String> {
        self.position.validate()?;
        self.amplitude.validate()?;
        self.duration_seconds.validate()?;
        self.radius.validate()?;
        Ok(())
    }
}
impl ValidateCamera for CameraBwModeRequest {
    fn validate(&self) -> Result<(), String> {
        self.enabled.validate()?;
        self.frames.validate()?;
        Ok(())
    }
}
impl ValidateCamera for CameraFollowRequest {
    fn validate(&self) -> Result<(), String> {
        self.object_id.validate()?;
        self.snap_to_unit.validate()?;
        Ok(())
    }
}
impl ValidateCamera for CameraLookTowardObjectRequest {
    fn validate(&self) -> Result<(), String> {
        self.object_id.validate()?;
        self.duration_seconds.validate()?;
        self.hold_seconds.validate()?;
        self.ease_in_seconds.validate()?;
        self.ease_out_seconds.validate()?;
        Ok(())
    }
}
impl ValidateCamera for CameraLookTowardWaypointRequest {
    fn validate(&self) -> Result<(), String> {
        self.position.validate()?;
        self.duration_seconds.validate()?;
        self.ease_in_seconds.validate()?;
        self.ease_out_seconds.validate()?;
        self.reverse_rotation.validate()?;
        Ok(())
    }
}
impl ValidateCamera for CameraModFinalLookTowardRequest {
    fn validate(&self) -> Result<(), String> {
        self.position.validate()?;
        Ok(())
    }
}
impl ValidateCamera for CameraModFinalPitchRequest {
    fn validate(&self) -> Result<(), String> {
        self.pitch.validate()?;
        self.ease_in.validate()?;
        self.ease_out.validate()?;
        Ok(())
    }
}
impl ValidateCamera for CameraModFinalSpeedMultiplierRequest {
    fn validate(&self) -> Result<(), String> {
        self.multiplier.validate()?;
        Ok(())
    }
}
impl ValidateCamera for CameraModFinalZoomRequest {
    fn validate(&self) -> Result<(), String> {
        self.zoom.validate()?;
        self.ease_in.validate()?;
        self.ease_out.validate()?;
        Ok(())
    }
}
impl ValidateCamera for CameraModLookTowardRequest {
    fn validate(&self) -> Result<(), String> {
        self.position.validate()?;
        Ok(())
    }
}
impl ValidateCamera for CameraModRollingAverageRequest {
    fn validate(&self) -> Result<(), String> {
        self.frames.validate()?;
        Ok(())
    }
}
impl ValidateCamera for CameraMotionBlurRequest {
    fn validate(&self) -> Result<(), String> {
        if let Self::Jump { position, .. } = self {
            position.validate()?;
        }
        Ok(())
    }
}
impl ValidateCamera for CameraMoveToRequest {
    fn validate(&self) -> Result<(), String> {
        self.position.validate()?;
        self.seconds.validate()?;
        self.camera_stutter_seconds.validate()?;
        self.ease_in_seconds.validate()?;
        self.ease_out_seconds.validate()?;
        Ok(())
    }
}
impl ValidateCamera for CameraPathRequest {
    fn validate(&self) -> Result<(), String> {
        self.waypoint.validate()?;
        self.seconds.validate()?;
        self.camera_stutter_seconds.validate()?;
        self.ease_in_seconds.validate()?;
        self.ease_out_seconds.validate()?;
        Ok(())
    }
}
impl ValidateCamera for CameraPitchRequest {
    fn validate(&self) -> Result<(), String> {
        self.pitch.validate()?;
        self.duration_seconds.validate()?;
        self.ease_in_seconds.validate()?;
        self.ease_out_seconds.validate()?;
        Ok(())
    }
}
impl ValidateCamera for CameraResetRequest {
    fn validate(&self) -> Result<(), String> {
        self.position.validate()?;
        self.duration_seconds.validate()?;
        self.ease_in_seconds.validate()?;
        self.ease_out_seconds.validate()?;
        Ok(())
    }
}
impl ValidateCamera for CameraRotateRequest {
    fn validate(&self) -> Result<(), String> {
        self.rotations.validate()?;
        self.duration_seconds.validate()?;
        self.ease_in_seconds.validate()?;
        self.ease_out_seconds.validate()?;
        Ok(())
    }
}
impl ValidateCamera for CameraSetDefaultRequest {
    fn validate(&self) -> Result<(), String> {
        self.pitch.validate()?;
        self.angle.validate()?;
        self.max_height.validate()?;
        Ok(())
    }
}
impl ValidateCamera for CameraSetupRequest {
    fn validate(&self) -> Result<(), String> {
        self.position.validate()?;
        self.zoom.validate()?;
        self.pitch.validate()?;
        self.look_toward.validate()?;
        Ok(())
    }
}
impl ValidateCamera for CameraSlaveModeRequest {
    fn validate(&self) -> Result<(), String> {
        self.thing_template_name.validate()?;
        self.bone_name.validate()?;
        Ok(())
    }
}
impl ValidateCamera for CameraTetherRequest {
    fn validate(&self) -> Result<(), String> {
        self.object_id.validate()?;
        self.snap_to_unit.validate()?;
        self.play.validate()?;
        Ok(())
    }
}
impl ValidateCamera for CameraZoomRequest {
    fn validate(&self) -> Result<(), String> {
        self.zoom.validate()?;
        self.duration_seconds.validate()?;
        self.ease_in_seconds.validate()?;
        self.ease_out_seconds.validate()?;
        Ok(())
    }
}
impl ValidateCamera for ScreenShakeRequest {
    fn validate(&self) -> Result<(), String> {
        self.intensity.validate()?;
        Ok(())
    }
}
impl ValidateCamera for SetFpsLimitRequest {
    fn validate(&self) -> Result<(), String> {
        self.fps.validate()?;
        Ok(())
    }
}
impl ValidateCamera for ViewGuardbandRequest {
    fn validate(&self) -> Result<(), String> {
        self.x_bias.validate()?;
        self.y_bias.validate()?;
        Ok(())
    }
}
impl ValidateCamera for VisualSpeedMultiplierRequest {
    fn validate(&self) -> Result<(), String> {
        self.multiplier.validate()?;
        Ok(())
    }
}
