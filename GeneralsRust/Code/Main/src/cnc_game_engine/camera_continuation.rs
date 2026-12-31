//! Native continuation of the session camera and native input adapter. Original View v1
//! is unchanged; this payload retains state that original Xfer did not promise.
use super::camera_height::CameraHeightContinuation;
#[cfg(feature = "renderer")]
use super::modern_orders::continuation::SavedPlans;
use super::mouse::LookAtContinuation;
use super::native_display::NativeDisplayContinuation;
#[cfg(all(test, feature = "renderer"))]
use super::native_display::NativeDisplayState;
#[cfg(not(feature = "renderer"))]
use super::planned_orders::SavedPlans;
use crate::presentation_frame::camera::ScriptCameraShaker;
use crate::presentation_frame::camera::{SessionCamera, continuation::CameraAxes};
use glam::Vec3;
use serde::{Deserialize, Serialize};
#[cfg(feature = "renderer")]
mod native;
#[cfg(feature = "renderer")]
pub(super) use native::client_frame;

/// What the active left-button gesture must do once it is released.
///
/// C++ routes physical world clicks through `PlaceEventTranslator`,
/// `GUICommandTranslator`, `SelectionTranslator`, and `CommandTranslator` in
/// that order.  Main receives the OS edge directly, so it retains this tiny
/// per-gesture decision rather than treating alternate mouse as a blind button
/// swap.  In particular, an armed map/build command stays on LMB in both
/// mouse layouts, while classic (non-alternate) LMB context commands wait long
/// enough to yield to a selection-box drag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub(crate) enum LeftMouseReleaseBehavior {
    #[default]
    Selection,
    ContextCommand,
    /// A target/action was already consumed on the press edge, so its release
    /// must not clear the selection or issue a second command.
    Suppress,
    /// Mouse motion has started a selection marquee for this held gesture.
    SelectionDragHint,
    /// A marquee is active, with classic contextual click handling still deferred.
    ContextCommandDragHint,
}

/// Native view and input state captured by the receiving engine.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct NativeCameraContinuation(CameraState, NativeCameraExtras);

/// A host without the construction planner can load ordinary native saves.
/// A populated plan must be understood before replacing the current match.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
enum BlueprintContinuation {
    #[default]
    Empty,
    #[cfg(gpui_menu_native)]
    Plans(super::gpui_single_host::build_plans::SavedBlueprintPlans),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
enum ProductionContinuation {
    #[default]
    Empty,
    #[cfg(feature = "game_client")]
    Repeat(super::modern_production::SavedProductionLoops),
}

/// Complete view and limiter state captured with native input.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct NativeCameraExtras {
    fps_limiter: (bool, i32),
    rotation_timing: crate::presentation_frame::camera::rotation::RotationTiming,
    rotation_registers: crate::presentation_frame::camera::registers::RotationRegistersState,
    filter: Option<(glam::Vec2, Vec3)>,
    completed_view: glam::Mat4,
    camera_settings: crate::presentation_frame::camera::settings::CameraSettings,
    clip_policy: crate::presentation_frame::camera::clip::CameraClipPolicy,
    shake_policy: crate::presentation_frame::camera::shake_rules::CameraShakePolicy,
    follow_snap_immediate: bool,
    constraints: crate::presentation_frame::camera::constraints::CameraConstraints,
    planned_orders: SavedPlans,
    production_loops: ProductionContinuation,
    blueprints: BlueprintContinuation,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CameraState {
    pose: CompletedPose,
    height: CameraHeightContinuation,
    look_at: LookAtContinuation,
    display: NativeDisplayContinuation,
    slave: Option<(String, String)>,
    cursor: Option<String>,
    control_group_click: Option<(u8, u64)>,
    camera_position: Vec3,
    camera_target: Vec3,
    scripted_camera_constraint_widen: Option<(f32, f32, f32, f32)>,
    axes: CameraAxes,
    camera_shake_offset: Vec3,
    camera_shake_rotation: Vec3,
    screen_shake_intensity: f32,
    screen_shake_angle_cos: f32,
    screen_shake_angle_sin: f32,
    script_camera_shakers: Vec<ScriptCameraShaker>,
    camera_follow_factor: f32,
    input: CameraInput,
    frame_counter: u32,
    ages: InputAges,
}

/// View observations come from the last committed transform, which can lag
/// the scripted axes during fast-camera steps.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct CompletedPose {
    eye: Vec3,
    forward: Vec3,
    up: Vec3,
}

impl CompletedPose {
    fn capture(matrix: glam::Mat4) -> Result<Self, String> {
        let inverse = crate::presentation_frame::camera::pose::inverse_camera_transform(matrix)?;
        Ok(Self {
            eye: inverse.transform_point3(Vec3::ZERO),
            forward: inverse.transform_vector3(Vec3::NEG_Z),
            up: inverse.transform_vector3(Vec3::Y),
        })
    }

    fn matches(&self, eye: Vec3, forward: Vec3, up: Vec3) -> bool {
        let same =
            |a: Vec3, b: Vec3| a.to_array().map(f32::to_bits) == b.to_array().map(f32::to_bits);
        same(self.eye, eye) && same(self.forward, forward) && same(self.up, up)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct CameraInput {
    keys_pressed: std::collections::BTreeSet<winit::keyboard::Key>,
    mouse_position: (f32, f32),
    mouse_cursor_seen: bool,
    mouse_world_position: Vec3,
    sticky_waypoint_mode: bool,
    sticky_auto_attack: bool,
    use_alternate_mouse: bool,
    is_dragging: bool,
    selection_start: Option<Vec3>,
    selection_start_screen: Option<(f32, f32)>,
    last_click_position: Option<(f32, f32)>,
    last_right_click_screen: Option<(f32, f32)>,
    left_click_release_behavior: LeftMouseReleaseBehavior,
    displayed_max_selection_warning: bool,
    lmb_context_started_physically: bool,
    rmb_scroll_anchor: Option<(f32, f32)>,
    is_rmb_scrolling: bool,
    move_rmb_scroll_anchor: bool,
    draw_rmb_scroll_anchor: bool,
    rmb_scroll_started_physically: bool,
    rmb_deselect_down_screen: Option<(f32, f32)>,
    rmb_deselect_down_camera: Option<Vec3>,
    is_mmb_rotating: bool,
    mmb_anchor: Option<(f32, f32)>,
    selected_objects: Vec<crate::game_logic::ObjectId>,
    camera_view_bookmarks: [Option<Vec3>; 8],
    camera_rotate_left_held: bool,
    camera_rotate_right_held: bool,
    camera_zoom_in_held: bool,
    camera_zoom_out_held: bool,
    camera_tracking_selection: bool,
    replay_fast_forward: bool,
    prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click: bool,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
struct InputAges {
    script_fps_limit_last_tick_age: Option<u64>,
    last_click_time_age: Option<u64>,
    last_right_click_time_age: Option<u64>,
    rmb_deselect_down_at_age: Option<u64>,
}

impl CameraState {
    /// One projection for live admission and detached cross-block validation.
    /// All values were validated before admission; no callbacks or clocks run.
    fn admit_session_camera_fields(&self, camera: &mut SessionCamera) {
        camera.native_camera.admit_continuation(self.height.clone());
        camera.camera_slave_mode = self.slave.as_ref().map(|(thing_template_name, bone_name)| {
            crate::game_logic::mission_scripts::CameraSlaveModeRequest {
                thing_template_name: thing_template_name.clone(),
                bone_name: bone_name.clone(),
            }
        });
        camera.camera_position = self.camera_position;
        camera.scripted_camera_constraint_widen = self.scripted_camera_constraint_widen;
        self.axes.admit_zoom(camera);
        self.axes.admit_angles(camera);
        camera.camera_shake_rotation = self.camera_shake_rotation;
        camera.script_camera_shakers = self.script_camera_shakers.clone();
        camera.camera_follow_factor = self.camera_follow_factor;
    }

    #[cfg(test)]
    fn completed_view(&self) -> glam::Mat4 {
        glam::Mat4::look_at_rh(
            self.pose.eye,
            self.pose.eye + self.pose.forward,
            self.pose.up,
        )
    }
}

impl NativeCameraContinuation {
    fn completed_view(&self) -> glam::Mat4 {
        self.1.completed_view
    }

    /// Decode/capture validates each record independently; this detects two
    /// individually valid records that refer to different camera continuations.
    pub(crate) fn validate_logic_continuation(
        &self,
        logic: &crate::game_logic::LogicCameraContinuation,
    ) -> Result<(), String> {
        let view = &self.1;
        if logic.owned_rotation_registers() != &view.rotation_registers {
            return Err("logic/native complete camera registers disagree".into());
        }
        if !logic
            .owned_rotation_timing()
            .same_observation(view.rotation_timing)
        {
            return Err("logic/native scalar rotation time disagrees".into());
        }
        if logic.owned_shake_policy() != view.shake_policy {
            return Err("logic/native shake policy disagrees".into());
        }
        if logic.owned_clip_policy() != view.clip_policy {
            return Err("logic/native clip policy disagrees".into());
        }
        if logic.owned_camera_settings() != view.camera_settings {
            return Err("logic/native captured camera settings disagree".into());
        }
        if logic.owned_constraints() != self.1.constraints {
            return Err("logic/native constraint cache disagrees".into());
        }
        if logic.owned_follow_snap_immediate() != self.1.follow_snap_immediate {
            return Err("logic/native pending follow snap disagrees".into());
        }
        let owned = logic.owned_camera_state();
        owned.validate_completed_view(view.completed_view)?;
        let (eye, forward, up) = owned.completed_pose()?;
        if !self.0.pose.matches(eye, forward, up) {
            return Err("logic/native completed camera pose disagrees".into());
        }
        let mut camera = SessionCamera::default();
        self.0.admit_session_camera_fields(&mut camera);
        camera.rotation_registers =
            crate::presentation_frame::camera::registers::RotationRegisters::restore(
                view.rotation_registers.clone(),
            );
        camera.rotation = view.rotation_timing;
        camera.view_matrix = self.completed_view();
        #[cfg(feature = "game_client")]
        {
            let (scroll, previous_target) = self.1.filter.unwrap_or_default();
            camera.native_filter_scroll = scroll;
            camera.native_filter_previous_target = previous_target;
        }
        logic.validate_native_projection(&camera, self.0.camera_target)
    }

    pub(crate) fn camera_persist(&self) -> crate::save_load::snapshot::CameraPersist {
        crate::save_load::snapshot::CameraPersist {
            angle: self.0.axes.yaw.value,
            position: self.0.camera_position.to_array(),
            target: self.0.camera_target.to_array(),
            zoom: self.0.axes.zoom.value,
        }
    }
}

pub(super) fn cursor_name(name: &str) -> Option<&'static str> {
    cursor_presentation(name).map(|(name, _)| name)
}
pub(super) fn cursor_presentation(name: &str) -> Option<(&'static str, winit::window::CursorIcon)> {
    use winit::window::CursorIcon;
    match name {
        "Attack" => Some(("Attack", CursorIcon::Crosshair)),
        "AttackMove" => Some(("AttackMove", CursorIcon::Crosshair)),
        "AttackObj" => Some(("AttackObj", CursorIcon::Crosshair)),
        "Build" => Some(("Build", CursorIcon::Cell)),
        "CaptureBuilding" => Some(("CaptureBuilding", CursorIcon::Cell)),
        "CombatDrop" => Some(("CombatDrop", CursorIcon::Move)),
        "DoRepair" => Some(("DoRepair", CursorIcon::Progress)),
        "Dock" => Some(("Dock", CursorIcon::AllScroll)),
        "EnterAggressively" => Some(("EnterAggressively", CursorIcon::Copy)),
        "EnterFriendly" => Some(("EnterFriendly", CursorIcon::Copy)),
        "ForceAttackGround" => Some(("ForceAttackGround", CursorIcon::Crosshair)),
        "ForceAttackObj" => Some(("ForceAttackObj", CursorIcon::Crosshair)),
        "GenericInvalid" => Some(("GenericInvalid", CursorIcon::NotAllowed)),
        "GetHealed" => Some(("GetHealed", CursorIcon::Progress)),
        "GetRepaired" => Some(("GetRepaired", CursorIcon::Progress)),
        "Hack" => Some(("Hack", CursorIcon::Cell)),
        "InvalidBuild" => Some(("InvalidBuild", CursorIcon::NotAllowed)),
        "Move" => Some(("Move", CursorIcon::AllScroll)),
        "Normal" => Some(("Normal", CursorIcon::Default)),
        "OutRange" => Some(("OutRange", CursorIcon::NotAllowed)),
        "ParticleUplinkCannon" => Some(("ParticleUplinkCannon", CursorIcon::Crosshair)),
        "PlaceBeacon" => Some(("PlaceBeacon", CursorIcon::Cell)),
        "ResumeConstruction" => Some(("ResumeConstruction", CursorIcon::Progress)),
        "Scroll" => Some(("Scroll", CursorIcon::AllScroll)),
        "Select" => Some(("Select", CursorIcon::Pointer)),
        "SetRallyPoint" => Some(("SetRallyPoint", CursorIcon::Cell)),
        "Target" => Some(("Target", CursorIcon::Crosshair)),
        "Waypoint" => Some(("Waypoint", CursorIcon::Cell)),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
mod validation;

#[cfg(test)]
mod typed_record_tests;
#[cfg(test)]
use typed_record_tests::{record_for_camera, roundtrip_record};

#[cfg(test)]
#[path = "camera_continuation/owner_consistency_tests.rs"]
mod owner_consistency_tests;

#[cfg(test)]
#[path = "camera_continuation/default_owner_tests.rs"]
mod default_owner_tests;
