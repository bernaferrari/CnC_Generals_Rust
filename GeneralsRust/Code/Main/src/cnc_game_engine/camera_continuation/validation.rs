//! Detached validation before any owner mutation.
use super::*;

impl NativeCameraContinuation {
    pub(crate) fn validate(&self) -> Result<(), String> {
        let Self(camera, extras) = self;
        camera.validate_with_completed_view(extras.completed_view)?;
        extras.planned_orders.validate()?;
        #[cfg(feature = "game_client")]
        if let ProductionContinuation::Repeat(loops) = &extras.production_loops {
            loops.validate()?;
        }
        #[cfg(gpui_menu_native)]
        if let BlueprintContinuation::Plans(plans) = &extras.blueprints {
            plans.validate()?;
        }
        extras.constraints.validate()?;
        extras.camera_settings.validate()?;
        extras.shake_policy.validate()?;
        if let Some((scroll, previous)) = extras.filter {
            if !scroll.is_finite() || !previous.is_finite() {
                return Err("invalid camera filter scroll".into());
            }
        }
        let timing = extras.rotation_timing;
        if !camera.axes.yaw.matches_timing(timing) {
            return Err("native rotation observation disagrees with canonical timing".into());
        }
        extras.rotation_registers.validate_timing(timing)?;
        if !camera
            .axes
            .yaw
            .matches_registers(&extras.rotation_registers)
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
        let pose = CompletedPose::capture(matrix)?;
        if !pose.eye.is_finite()
            || !pose.forward.is_finite()
            || !pose.up.is_finite()
            || !self.pose.matches(pose.eye, pose.forward, pose.up)
        {
            return Err("native camera matrix and pose observations disagree".into());
        }
        self.height.validate()?;
        self.look_at.validate()?;
        NativeDisplayState::validate_continuation(&self.display)?;
        if self.control_group_click.is_some_and(|(group, _)| group > 9)
            || self
                .cursor
                .as_deref()
                .is_some_and(|name| cursor_name(name).is_none())
            || self
                .slave
                .as_ref()
                .is_some_and(|(template, bone)| template.len() > 4096 || bone.len() > 4096)
            || self.input.keys_pressed.len() > 512
            || self.input.selected_objects.len() > 65536
            || self.script_camera_shakers.len() > 4096
        {
            return Err("invalid camera input or collection bounds".into());
        }
        if !self.camera_position.is_finite()
            || !self.camera_target.is_finite()
            || !self.axes.is_finite()
            || !self.camera_shake_offset.is_finite()
            || !self.camera_shake_rotation.is_finite()
            || !self.screen_shake_intensity.is_finite()
            || !self.screen_shake_angle_cos.is_finite()
            || !self.screen_shake_angle_sin.is_finite()
            || !self.camera_follow_factor.is_finite()
            || !self.input.positions_are_finite()
        {
            return Err("nonfinite camera continuation".into());
        }
        if self.axes.zoom.value <= 0.0
            || self
                .input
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

impl CameraInput {
    fn positions_are_finite(&self) -> bool {
        let screen = [
            Some(self.mouse_position),
            self.selection_start_screen,
            self.last_click_position,
            self.last_right_click_screen,
            self.rmb_scroll_anchor,
            self.rmb_deselect_down_screen,
            self.mmb_anchor,
        ];
        let world = [
            Some(self.mouse_world_position),
            self.selection_start,
            self.rmb_deselect_down_camera,
        ];
        screen.into_iter().flatten().all(finite_pair)
            && world.into_iter().flatten().all(|point| point.is_finite())
    }
}

fn finite_pair((x, y): (f32, f32)) -> bool {
    x.is_finite() && y.is_finite()
}
