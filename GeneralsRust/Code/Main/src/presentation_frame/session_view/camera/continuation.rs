//! Detached complete camera value for the V2 session continuation.
//! This record is not the historical Native CameraState or five-field HAG wire.
use super::SessionCamera;
use super::height::CameraHeightContinuation;
use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};

use super::pose::inverse_camera_transform;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct HeightState {
    legacy: CameraHeightContinuation,
    basis_pitch_degrees: f32,
    basis_yaw_degrees: f32,
}

/// Scalar observations are shared by the world archive and native sidecar.
/// The native wire stores these three axes consecutively, with FX pitch
/// between pitch and yaw. The world wire inserts height and filter after zoom.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub(crate) struct CameraAxis {
    pub(crate) value: f32,
    pub(crate) target: Option<f32>,
    pub(crate) start: f32,
    pub(crate) duration: f32,
    pub(crate) frame: u32,
    pub(crate) ease_in: f32,
    pub(crate) ease_out: f32,
}

impl CameraAxis {
    fn is_finite(&self) -> bool {
        [
            self.value,
            self.start,
            self.duration,
            self.ease_in,
            self.ease_out,
        ]
        .into_iter()
        .all(f32::is_finite)
            && self.target.is_none_or(f32::is_finite)
    }

    pub(crate) fn matches_timing(&self, timing: super::rotation::RotationTiming) -> bool {
        timing.duration_seconds().to_bits() == self.duration.to_bits()
            && timing.ease_in().to_bits() == self.ease_in.to_bits()
            && timing.ease_out().to_bits() == self.ease_out.to_bits()
    }

    pub(crate) fn matches_registers(
        &self,
        state: &super::registers::RotationRegistersState,
    ) -> bool {
        let (start, target) =
            super::registers::RotationRegisters::restore(state.clone()).legacy_scalar(self.value);
        start.to_bits() == self.start.to_bits()
            && target.map(f32::to_bits) == self.target.map(f32::to_bits)
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub(crate) struct CameraAxes {
    pub(crate) zoom: CameraAxis,
    pub(crate) pitch: CameraAxis,
    pub(crate) fx_pitch: f32,
    pub(crate) yaw: CameraAxis,
}

impl CameraAxes {
    pub(crate) fn capture(camera: &SessionCamera) -> Self {
        let (start, target) = camera
            .rotation_registers
            .legacy_scalar(camera.camera_yaw_radians);
        Self {
            zoom: CameraAxis {
                value: camera.camera_zoom,
                target: camera.camera_zoom_target,
                start: camera.camera_zoom_start,
                duration: camera.camera_zoom_duration,
                frame: camera.camera_zoom_frame,
                ease_in: camera.camera_zoom_ease_in,
                ease_out: camera.camera_zoom_ease_out,
            },
            pitch: CameraAxis {
                value: camera.camera_pitch_radians,
                target: camera.camera_pitch_target,
                start: camera.camera_pitch_start,
                duration: camera.camera_pitch_duration,
                frame: camera.camera_pitch_frame,
                ease_in: camera.camera_pitch_ease_in,
                ease_out: camera.camera_pitch_ease_out,
            },
            fx_pitch: camera.camera_fx_pitch,
            yaw: CameraAxis {
                value: camera.camera_yaw_radians,
                target,
                start,
                duration: camera.rotation.duration_seconds(),
                frame: camera.camera_yaw_frame,
                ease_in: camera.rotation.ease_in(),
                ease_out: camera.rotation.ease_out(),
            },
        }
    }

    pub(crate) fn is_finite(&self) -> bool {
        self.zoom.is_finite()
            && self.pitch.is_finite()
            && self.fx_pitch.is_finite()
            && self.yaw.is_finite()
    }

    pub(crate) fn admit_zoom(&self, camera: &mut SessionCamera) {
        camera.camera_zoom = self.zoom.value;
        camera.camera_zoom_target = self.zoom.target;
        camera.camera_zoom_start = self.zoom.start;
        camera.camera_zoom_duration = self.zoom.duration;
        camera.camera_zoom_frame = self.zoom.frame;
        camera.camera_zoom_ease_in = self.zoom.ease_in;
        camera.camera_zoom_ease_out = self.zoom.ease_out;
    }

    /// Rotation registers and timing have a separate canonical record.
    pub(crate) fn admit_angles(&self, camera: &mut SessionCamera) {
        camera.camera_pitch_radians = self.pitch.value;
        camera.camera_pitch_target = self.pitch.target;
        camera.camera_pitch_start = self.pitch.start;
        camera.camera_pitch_duration = self.pitch.duration;
        camera.camera_pitch_frame = self.pitch.frame;
        camera.camera_pitch_ease_in = self.pitch.ease_in;
        camera.camera_pitch_ease_out = self.pitch.ease_out;
        camera.camera_fx_pitch = self.fx_pitch;
        camera.camera_yaw_radians = self.yaw.value;
        camera.camera_yaw_frame = self.yaw.frame;
    }
}

#[derive(Debug, Clone)]
pub(crate) struct SessionCameraState {
    camera_position: Vec3,
    scripted_camera_constraint_widen: Option<(f32, f32, f32, f32)>,
    native_camera: HeightState,
    native_filter_scroll: Option<glam::Vec2>,
    native_filter_previous_target: Option<Vec3>,
    camera_shake_rotation: Vec3,
    script_camera_shakers: Vec<super::ScriptCameraShaker>,
    camera_slave_mode: Option<crate::game_logic::mission_scripts::CameraSlaveModeRequest>,
    view_matrix: Mat4,
    projection_matrix: Mat4,
    camera_follow_factor: f32,
    axes: CameraAxes,
}

// The window acceptance report reads the historical keys. Binary saves also
// depend on the precise placement of height and filter between the axes.
generals_sim::flat_snapshot! {
    SessionCameraState, "SessionCameraState", {
        camera_position: Vec3 => camera_position,
        scripted_camera_constraint_widen: Option<(f32, f32, f32, f32)> => scripted_camera_constraint_widen,
        camera_zoom: f32 => axes.zoom.value,
        camera_zoom_target: Option<f32> => axes.zoom.target,
        camera_zoom_start: f32 => axes.zoom.start,
        camera_zoom_duration: f32 => axes.zoom.duration,
        camera_zoom_frame: u32 => axes.zoom.frame,
        camera_zoom_ease_in: f32 => axes.zoom.ease_in,
        camera_zoom_ease_out: f32 => axes.zoom.ease_out,
        native_camera: HeightState => native_camera,
        native_filter_scroll: Option<glam::Vec2> => native_filter_scroll,
        native_filter_previous_target: Option<Vec3> => native_filter_previous_target,
        camera_pitch_radians: f32 => axes.pitch.value,
        camera_pitch_target: Option<f32> => axes.pitch.target,
        camera_pitch_start: f32 => axes.pitch.start,
        camera_pitch_duration: f32 => axes.pitch.duration,
        camera_pitch_frame: u32 => axes.pitch.frame,
        camera_pitch_ease_in: f32 => axes.pitch.ease_in,
        camera_pitch_ease_out: f32 => axes.pitch.ease_out,
        camera_fx_pitch: f32 => axes.fx_pitch,
        camera_yaw_radians: f32 => axes.yaw.value,
        camera_yaw_target: Option<f32> => axes.yaw.target,
        camera_yaw_start: f32 => axes.yaw.start,
        camera_yaw_duration: f32 => axes.yaw.duration,
        camera_yaw_frame: u32 => axes.yaw.frame,
        camera_yaw_ease_in: f32 => axes.yaw.ease_in,
        camera_yaw_ease_out: f32 => axes.yaw.ease_out,
        camera_shake_rotation: Vec3 => camera_shake_rotation,
        script_camera_shakers: Vec<super::ScriptCameraShaker> => script_camera_shakers,
        camera_slave_mode: Option<crate::game_logic::mission_scripts::CameraSlaveModeRequest> => camera_slave_mode,
        view_matrix: Mat4 => view_matrix,
        projection_matrix: Mat4 => projection_matrix,
        camera_follow_factor: f32 => camera_follow_factor,
    } |saved| {
        Self {
            camera_position: saved.camera_position,
            scripted_camera_constraint_widen: saved.scripted_camera_constraint_widen,
            native_camera: saved.native_camera,
            native_filter_scroll: saved.native_filter_scroll,
            native_filter_previous_target: saved.native_filter_previous_target,
            camera_shake_rotation: saved.camera_shake_rotation,
            script_camera_shakers: saved.script_camera_shakers,
            camera_slave_mode: saved.camera_slave_mode,
            view_matrix: saved.view_matrix,
            projection_matrix: saved.projection_matrix,
            camera_follow_factor: saved.camera_follow_factor,
            axes: CameraAxes {
                zoom: CameraAxis {
                    value: saved.camera_zoom,
                    target: saved.camera_zoom_target,
                    start: saved.camera_zoom_start,
                    duration: saved.camera_zoom_duration,
                    frame: saved.camera_zoom_frame,
                    ease_in: saved.camera_zoom_ease_in,
                    ease_out: saved.camera_zoom_ease_out,
                },
                pitch: CameraAxis {
                    value: saved.camera_pitch_radians,
                    target: saved.camera_pitch_target,
                    start: saved.camera_pitch_start,
                    duration: saved.camera_pitch_duration,
                    frame: saved.camera_pitch_frame,
                    ease_in: saved.camera_pitch_ease_in,
                    ease_out: saved.camera_pitch_ease_out,
                },
                fx_pitch: saved.camera_fx_pitch,
                yaw: CameraAxis {
                    value: saved.camera_yaw_radians,
                    target: saved.camera_yaw_target,
                    start: saved.camera_yaw_start,
                    duration: saved.camera_yaw_duration,
                    frame: saved.camera_yaw_frame,
                    ease_in: saved.camera_yaw_ease_in,
                    ease_out: saved.camera_yaw_ease_out,
                },
            },
        }
    }
}

impl SessionCameraState {
    pub(crate) fn validate_register_observation(
        &self,
        state: &crate::presentation_frame::camera::registers::RotationRegistersState,
    ) -> Result<(), String> {
        state.validate()?;
        if !self.axes.yaw.matches_registers(state) {
            return Err("camera register projection disagrees with historical observation".into());
        }
        Ok(())
    }

    pub(crate) fn validate_rotation_observation(
        &self,
        timing: crate::presentation_frame::camera::rotation::RotationTiming,
    ) -> Result<(), String> {
        timing.validate()?;
        if !self.axes.yaw.matches_timing(timing) {
            return Err("rotation observation disagrees with canonical timing".into());
        }
        Ok(())
    }

    pub(crate) fn capture(camera: &SessionCamera) -> Self {
        Self {
            camera_position: camera.camera_position,
            scripted_camera_constraint_widen: camera.scripted_camera_constraint_widen,
            axes: CameraAxes::capture(camera),
            native_camera: HeightState {
                legacy: camera.native_camera.capture_continuation(),
                basis_pitch_degrees: camera.native_camera.basis_pitch_degrees(),
                basis_yaw_degrees: camera.native_camera.basis_yaw_degrees(),
            },
            native_filter_scroll: {
                #[cfg(feature = "game_client")]
                {
                    Some(camera.native_filter_scroll)
                }
                #[cfg(not(feature = "game_client"))]
                {
                    None
                }
            },
            native_filter_previous_target: {
                #[cfg(feature = "game_client")]
                {
                    Some(camera.native_filter_previous_target)
                }
                #[cfg(not(feature = "game_client"))]
                {
                    None
                }
            },
            camera_shake_rotation: camera.camera_shake_rotation,
            script_camera_shakers: camera.script_camera_shakers.clone(),
            camera_slave_mode: camera.camera_slave_mode.clone(),
            view_matrix: camera.view_matrix,
            projection_matrix: camera.projection_matrix,
            camera_follow_factor: camera.camera_follow_factor,
        }
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        self.native_camera.legacy.validate()?;
        if !self.native_camera.basis_pitch_degrees.is_finite()
            || !self.native_camera.basis_yaw_degrees.is_finite()
        {
            return Err("nonfinite camera basis angles".into());
        }
        if !self.axes.is_finite()
            || !self.camera_follow_factor.is_finite()
            || !self.camera_position.is_finite()
            || !self.camera_shake_rotation.is_finite()
            || self
                .native_filter_scroll
                .is_some_and(|value| !value.is_finite())
            || self
                .native_filter_previous_target
                .is_some_and(|value| !value.is_finite())
            || self.axes.zoom.value <= 0.0
            || self
                .scripted_camera_constraint_widen
                .is_some_and(|(lo_x, hi_x, lo_y, hi_y)| {
                    ![lo_x, hi_x, lo_y, hi_y].into_iter().all(f32::is_finite)
                        || lo_x > hi_x
                        || lo_y > hi_y
                })
        {
            return Err("invalid session camera pose or axis continuation".into());
        }
        inverse_camera_transform(self.view_matrix)?;
        // Projection is intentionally projective, never an affine view matrix.
        let projection = self.projection_matrix;
        let determinant = projection.determinant();
        if !projection.is_finite() || !determinant.is_finite() || determinant == 0.0 {
            return Err("invalid completed session camera matrix".into());
        }
        if projection
            .try_inverse()
            .is_none_or(|inverse| !inverse.is_finite())
        {
            return Err("nonfinite inverse session camera matrix".into());
        }
        if self.script_camera_shakers.len() > 4096
            || self.script_camera_shakers.iter().any(|value| {
                !value.epicenter.is_finite()
                    || !value.radius.is_finite()
                    || !value.duration_seconds.is_finite()
                    || !value.elapsed_seconds.is_finite()
                    || !value.intensity.is_finite()
                    || !value.omega.is_finite()
                    || !value.phi.is_finite()
            })
            || self.camera_slave_mode.as_ref().is_some_and(|value| {
                value.thing_template_name.len() > 4096 || value.bone_name.len() > 4096
            })
        {
            return Err("invalid session camera effects or slave continuation".into());
        }
        #[cfg(not(feature = "game_client"))]
        if self.native_filter_scroll.is_some() || self.native_filter_previous_target.is_some() {
            return Err("saved native camera filter requires the GameClient feature".into());
        }
        Ok(())
    }

    /// The caller decoded/validated the whole candidate before any live mutation.
    pub(crate) fn admit(self, camera: &mut SessionCamera) {
        camera.camera_position = self.camera_position;
        camera.scripted_camera_constraint_widen = self.scripted_camera_constraint_widen;
        self.axes.admit_zoom(camera);
        camera.native_camera.admit_owned_continuation(
            self.native_camera.legacy,
            self.native_camera.basis_pitch_degrees,
            self.native_camera.basis_yaw_degrees,
        );
        #[cfg(feature = "game_client")]
        {
            camera.native_filter_scroll = self.native_filter_scroll.unwrap_or_default();
        }
        #[cfg(feature = "game_client")]
        {
            camera.native_filter_previous_target =
                self.native_filter_previous_target.unwrap_or_default();
        }
        self.axes.admit_angles(camera);
        camera.rotation_registers =
            crate::presentation_frame::camera::registers::RotationRegisters::import_v7_scalar(
                self.axes.yaw.start,
                self.axes.yaw.target,
            );
        camera.rotation = crate::presentation_frame::camera::rotation::RotationTiming::historical(
            self.axes.yaw.duration,
            self.axes.yaw.ease_in,
            self.axes.yaw.ease_out,
            camera.rotation.time,
        );
        camera.camera_shake_rotation = self.camera_shake_rotation;
        camera.script_camera_shakers = self.script_camera_shakers;
        camera.camera_slave_mode = self.camera_slave_mode;
        camera.view_matrix = self.view_matrix;
        camera.projection_matrix = self.projection_matrix;
        // View::xfer reaches the source angle and LookAt setters on restore.
        camera.terrain_center_refresh_pending = true;
        camera.camera_follow_factor = self.camera_follow_factor;
    }

    /// A native V2 record must describe this exact completed owner matrix;
    /// eye/forward/up alone cannot establish handedness, shear, or full scale.
    pub(crate) fn validate_completed_view(&self, matrix: Mat4) -> Result<(), String> {
        self.validate()?;
        if self.view_matrix.to_cols_array().map(f32::to_bits)
            != matrix.to_cols_array().map(f32::to_bits)
        {
            return Err("logic/native completed camera matrix disagrees".into());
        }
        Ok(())
    }

    /// Native85 stores these observations instead of the raw completed matrix.
    pub(crate) fn completed_pose(&self) -> Result<(Vec3, Vec3, Vec3), String> {
        self.validate()?;
        let inverse = inverse_camera_transform(self.view_matrix)?;
        Ok((
            inverse.transform_point3(Vec3::ZERO),
            inverse.transform_vector3(Vec3::NEG_Z),
            inverse.transform_vector3(Vec3::Y),
        ))
    }

    /// Compare Native85's detached projection before admission. Its wire omits
    /// basis angles and rebuilds matrices for the receiving viewport, so those
    /// are deliberately checked by the caller's completed-pose contract.
    pub(crate) fn validate_native_projection(&self, camera: &SessionCamera) -> Result<(), String> {
        self.validate()?;
        let mut projected = Self::capture(camera);
        projected.validate()?;
        projected.native_camera.basis_pitch_degrees = self.native_camera.basis_pitch_degrees;
        projected.native_camera.basis_yaw_degrees = self.native_camera.basis_yaw_degrees;
        projected.view_matrix = self.view_matrix;
        projected.projection_matrix = self.projection_matrix;
        let expected = generals_save::codec::encode(self).map_err(|error| error.to_string())?;
        let observed =
            generals_save::codec::encode(&projected).map_err(|error| error.to_string())?;
        if expected != observed {
            return Err("logic/native session camera continuation disagrees".into());
        }
        Ok(())
    }
}
