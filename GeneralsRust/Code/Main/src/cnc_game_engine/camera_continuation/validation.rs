//! Detached validation before any owner mutation.
use super::*;

impl NativeCameraContinuation {
    pub(crate) fn validate(&self) -> Result<(), String> {
        let Self(camera, extras) = self;
        camera.validate_with_completed_view(extras.completed_view)?;
        extras.constraints.validate()?;
        extras.camera_settings.validate()?;
        extras.shake_policy.validate()?;
        if let Some((scroll, previous)) = extras.filter {
            if !scroll.is_finite() || !previous.is_finite() {
                return Err("invalid camera filter scroll".into());
            }
        }
        let timing = extras.rotation_timing;
        if timing.duration_seconds().to_bits() != camera.camera_yaw_duration.to_bits()
            || timing.ease_in().to_bits() != camera.camera_yaw_ease_in.to_bits()
            || timing.ease_out().to_bits() != camera.camera_yaw_ease_out.to_bits()
        {
            return Err("native rotation observation disagrees with canonical timing".into());
        }
        extras.rotation_registers.validate_timing(timing)?;
        let (start, target) =
            crate::presentation_frame::camera::registers::RotationRegisters::restore(
                extras.rotation_registers.clone(),
            )
            .legacy_scalar(camera.camera_yaw_radians);
        if start.to_bits() != camera.camera_yaw_start.to_bits()
            || target.map(f32::to_bits) != camera.camera_yaw_target.map(f32::to_bits)
        {
            return Err("native camera register projection disagrees".into());
        }
        Ok(())
    }
}

impl CameraState {
    #[cfg(test)]
    pub(super) fn validate(&self) -> Result<(), String> {
        self.validate_with_completed_view(self.completed_view())
    }

    fn validate_with_completed_view(&self, matrix: glam::Mat4) -> Result<(), String> {
        let inverse =
            crate::presentation_frame::camera::pose::inverse_camera_transform(matrix)?;
        let same =
            |a: Vec3, b: Vec3| a.to_array().map(f32::to_bits) == b.to_array().map(f32::to_bits);
        let eye = inverse.transform_point3(Vec3::ZERO);
        let forward = inverse.transform_vector3(Vec3::NEG_Z);
        let up = inverse.transform_vector3(Vec3::Y);
        if !eye.is_finite()
            || !forward.is_finite()
            || !up.is_finite()
            || !same(eye, self.completed_eye)
            || !same(forward, self.completed_forward)
            || !same(up, self.completed_up)
        {
            return Err("native camera matrix and pose observations disagree".into());
        }
        self.height.validate()?;
        self.look_at.validate()?;
        NativeDisplayState::validate_continuation(&self.display)?;
        let now = Instant::now();
        if self
            .script_fps_limit_last_tick_age
            .is_some_and(|n| now.checked_sub(Duration::from_nanos(n)).is_none())
        {
            return Err("unrepresentable camera input age".into());
        }
        if self
            .last_click_time_age
            .is_some_and(|n| now.checked_sub(Duration::from_nanos(n)).is_none())
        {
            return Err("unrepresentable camera input age".into());
        }
        if self
            .last_right_click_time_age
            .is_some_and(|n| now.checked_sub(Duration::from_nanos(n)).is_none())
        {
            return Err("unrepresentable camera input age".into());
        }
        if self
            .rmb_deselect_down_at_age
            .is_some_and(|n| now.checked_sub(Duration::from_nanos(n)).is_none())
        {
            return Err("unrepresentable camera input age".into());
        }
        if self.control_group_click.is_some_and(|(group, n)| {
            group > 9 || now.checked_sub(Duration::from_nanos(n)).is_none()
        }) || self
            .cursor
            .as_deref()
            .is_some_and(|name| cursor_name(name).is_none())
            || self
                .slave
                .as_ref()
                .is_some_and(|(template, bone)| template.len() > 4096 || bone.len() > 4096)
            || self.keys_pressed.len() > 512
            || self.selected_objects.len() > 65536
            || self.script_camera_shakers.len() > 4096
        {
            return Err("invalid camera input or collection bounds".into());
        }
        if !self.camera_position.is_finite()
            || !self.camera_target.is_finite()
            || !self.camera_zoom.is_finite()
            || self.camera_zoom_target.is_some_and(|v| !v.is_finite())
            || !self.camera_zoom_start.is_finite()
            || !self.camera_zoom_duration.is_finite()
            || !self.camera_zoom_ease_in.is_finite()
            || !self.camera_zoom_ease_out.is_finite()
            || !self.camera_pitch_radians.is_finite()
            || self.camera_pitch_target.is_some_and(|v| !v.is_finite())
            || !self.camera_pitch_start.is_finite()
            || !self.camera_pitch_duration.is_finite()
            || !self.camera_pitch_ease_in.is_finite()
            || !self.camera_pitch_ease_out.is_finite()
            || !self.camera_fx_pitch.is_finite()
            || !self.camera_yaw_radians.is_finite()
            || self.camera_yaw_target.is_some_and(|v| !v.is_finite())
            || !self.camera_yaw_start.is_finite()
            || !self.camera_yaw_duration.is_finite()
            || !self.camera_yaw_ease_in.is_finite()
            || !self.camera_yaw_ease_out.is_finite()
            || !self.camera_shake_offset.is_finite()
            || !self.camera_shake_rotation.is_finite()
            || !self.screen_shake_intensity.is_finite()
            || !self.screen_shake_angle_cos.is_finite()
            || !self.screen_shake_angle_sin.is_finite()
            || !self.camera_follow_factor.is_finite()
            || !finite_pair(self.mouse_position)
            || !self.mouse_world_position.is_finite()
            || self.selection_start.is_some_and(|v| !v.is_finite())
            || self.selection_start_screen.is_some_and(|v| !finite_pair(v))
            || self.last_click_position.is_some_and(|v| !finite_pair(v))
            || self
                .last_right_click_screen
                .is_some_and(|v| !finite_pair(v))
            || self.rmb_scroll_anchor.is_some_and(|v| !finite_pair(v))
            || self
                .rmb_deselect_down_screen
                .is_some_and(|v| !finite_pair(v))
            || self
                .rmb_deselect_down_camera
                .is_some_and(|v| !v.is_finite())
            || self.mmb_anchor.is_some_and(|v| !finite_pair(v))
        {
            return Err("nonfinite camera continuation".into());
        }
        if self.camera_zoom <= 0.0
            || self
                .camera_view_bookmarks
                .iter()
                .flatten()
                .any(|v| !v.is_finite())
            || self
                .scripted_camera_constraint_widen
                .is_some_and(|(a, b, c, d)| {
                    !finite_pair((a, b)) || !finite_pair((c, d)) || a > b || c > d
                })
            || self.script_camera_shakers.iter().any(|v| {
                !v.epicenter.is_finite()
                    || !v.radius.is_finite()
                    || !v.duration_seconds.is_finite()
                    || !v.elapsed_seconds.is_finite()
                    || !v.intensity.is_finite()
                    || !v.omega.is_finite()
                    || !v.phi.is_finite()
            })
        {
            return Err("invalid camera pose, bounds or shaker".into());
        }
        Ok(())
    }
}
fn finite_pair((x, y): (f32, f32)) -> bool {
    x.is_finite() && y.is_finite()
}
