//! Capture and admit the interactive host. Detached decoding never runs these
//! operations and has no access to the window, clocks, selection, or planner.
use super::*;
use crate::cnc_game_engine::{CnCGameEngine, Instant};
use std::time::Duration;

impl CameraInput {
    fn capture(engine: &CnCGameEngine) -> Self {
        Self {
            keys_pressed: engine.keyboard.keys_pressed.iter().cloned().collect(),
            mouse_position: engine.pointer.mouse_position,
            mouse_cursor_seen: engine.pointer.mouse_cursor_seen,
            mouse_world_position: engine.pointer.mouse_world_position,
            sticky_waypoint_mode: engine.orders.sticky_waypoint_mode,
            sticky_auto_attack: engine.orders.sticky_auto_attack,
            use_alternate_mouse: engine.pointer.use_alternate_mouse,
            is_dragging: engine.selection.is_dragging,
            selection_start: engine.selection.selection_start,
            selection_start_screen: engine.selection.selection_start_screen,
            last_click_position: engine.pointer.last_click_position,
            last_right_click_screen: engine.pointer.last_right_click_screen,
            left_click_release_behavior: engine.pointer.left_click_release_behavior,
            displayed_max_selection_warning: engine.selection.displayed_max_selection_warning,
            lmb_context_started_physically: engine.pointer.lmb_context_started_physically,
            rmb_scroll_anchor: engine.pointer.rmb_scroll_anchor,
            is_rmb_scrolling: engine.pointer.is_rmb_scrolling,
            move_rmb_scroll_anchor: engine.pointer.move_rmb_scroll_anchor,
            draw_rmb_scroll_anchor: engine.pointer.draw_rmb_scroll_anchor,
            rmb_scroll_started_physically: engine.pointer.rmb_scroll_started_physically,
            rmb_deselect_down_screen: engine.pointer.rmb_deselect_down_screen,
            rmb_deselect_down_camera: engine.pointer.rmb_deselect_down_camera,
            is_mmb_rotating: engine.pointer.is_mmb_rotating,
            mmb_anchor: engine.pointer.mmb_anchor,
            selected_objects: engine.selection.selected_objects.clone(),
            camera_view_bookmarks: engine.camera.view_bookmarks,
            camera_rotate_left_held: engine.camera.rotate_left_held,
            camera_rotate_right_held: engine.camera.rotate_right_held,
            camera_zoom_in_held: engine.camera.zoom_in_held,
            camera_zoom_out_held: engine.camera.zoom_out_held,
            camera_tracking_selection: engine.camera.tracking_selection,
            replay_fast_forward: engine.replay.fast_forward,
            prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click: engine
                .pointer
                .prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click,
        }
    }

    fn admit(self, engine: &mut CnCGameEngine) {
        engine.keyboard.physical_keys.clear();
        engine.keyboard.keys_pressed = self.keys_pressed.into_iter().collect();
        engine.pointer.mouse_position = self.mouse_position;
        engine.pointer.mouse_cursor_seen = self.mouse_cursor_seen;
        engine.pointer.mouse_world_position = self.mouse_world_position;
        engine.orders.sticky_waypoint_mode = self.sticky_waypoint_mode;
        engine.orders.sticky_auto_attack = self.sticky_auto_attack;
        // Save archives record the original mouse scheme. GPUI owns the
        // local player's order button across loads, including old WND saves.
        #[cfg(gpui_menu_native)]
        let profile_controls = engine
            .application
            .gpui_menu
            .as_ref()
            .is_some_and(|host| host.in_process_mode);
        #[cfg(not(gpui_menu_native))]
        let profile_controls = false;
        if !profile_controls {
            engine.pointer.use_alternate_mouse = self.use_alternate_mouse;
        }
        engine.selection.is_dragging = self.is_dragging;
        engine.selection.selection_start = self.selection_start;
        engine.selection.selection_start_screen = self.selection_start_screen;
        engine.pointer.last_click_position = self.last_click_position;
        engine.pointer.last_right_click_screen = self.last_right_click_screen;
        engine.pointer.left_click_release_behavior = self.left_click_release_behavior;
        engine.selection.displayed_max_selection_warning = self.displayed_max_selection_warning;
        engine.pointer.lmb_context_started_physically = self.lmb_context_started_physically;
        engine.pointer.rmb_scroll_anchor = self.rmb_scroll_anchor;
        engine.pointer.is_rmb_scrolling = self.is_rmb_scrolling;
        engine.pointer.move_rmb_scroll_anchor = self.move_rmb_scroll_anchor;
        engine.pointer.draw_rmb_scroll_anchor = self.draw_rmb_scroll_anchor;
        engine.pointer.rmb_scroll_started_physically = self.rmb_scroll_started_physically;
        engine.pointer.rmb_deselect_down_screen = self.rmb_deselect_down_screen;
        engine.pointer.rmb_deselect_down_camera = self.rmb_deselect_down_camera;
        engine.pointer.is_mmb_rotating = self.is_mmb_rotating;
        engine.pointer.mmb_anchor = self.mmb_anchor;
        engine.selection.selected_objects = self.selected_objects;
        engine.camera.view_bookmarks = self.camera_view_bookmarks;
        engine.camera.rotate_left_held = self.camera_rotate_left_held;
        engine.camera.rotate_right_held = self.camera_rotate_right_held;
        engine.camera.zoom_in_held = self.camera_zoom_in_held;
        engine.camera.zoom_out_held = self.camera_zoom_out_held;
        engine.camera.tracking_selection = self.camera_tracking_selection;
        engine.replay.fast_forward = self.replay_fast_forward;
        engine
            .pointer
            .prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click =
            self.prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click;
    }
}

impl InputAges {
    fn capture(engine: &CnCGameEngine, now: Instant) -> Result<Self, String> {
        Ok(Self {
            script_fps_limit_last_tick_age: age(now, engine.clock.fps_limiter_last_tick)?,
            last_click_time_age: age(now, engine.pointer.last_click_time)?,
            last_right_click_time_age: age(now, engine.pointer.last_right_click_time)?,
            rmb_deselect_down_at_age: age(now, engine.pointer.rmb_deselect_down_at)?,
        })
    }

    fn admit(self, engine: &mut CnCGameEngine, now: Instant) {
        engine.clock.fps_limiter_last_tick = restore_age(now, self.script_fps_limit_last_tick_age);
        engine.pointer.last_click_time = restore_age(now, self.last_click_time_age);
        engine.pointer.last_right_click_time = restore_age(now, self.last_right_click_time_age);
        engine.pointer.rmb_deselect_down_at = restore_age(now, self.rmb_deselect_down_at_age);
    }
}

pub(in crate::cnc_game_engine) fn client_frame(engine: &CnCGameEngine) -> u32 {
    #[cfg(feature = "game_client")]
    {
        engine.control.game_client.get_frame()
    }
    #[cfg(not(feature = "game_client"))]
    {
        engine.match_view.logic_frame.unwrap_or(0)
    }
}

fn age(now: Instant, then: Option<Instant>) -> Result<Option<u64>, String> {
    then.map(|value| {
        u64::try_from(now.saturating_duration_since(value).as_nanos())
            .map_err(|_| "camera input age exceeds native range".to_owned())
    })
    .transpose()
}
fn restore_age(now: Instant, age: Option<u64>) -> Option<Instant> {
    // A fresh browser tab can have a younger clock than the saved input age.
    // Drop the unavailable gesture history and restore the camera normally.
    age.and_then(|nanos| now.checked_sub(Duration::from_nanos(nanos)))
}

impl CnCGameEngine {
    fn capture_native_camera_fields(&self) -> Result<CameraState, String> {
        let now = Instant::now();
        let camera = &self.game_logic.view.session_view.camera;
        let pose = CompletedPose::capture(camera.view_matrix)?;
        let view = self.game_logic.view.session_view.capture();
        Ok(CameraState {
            pose,
            height: camera.native_camera.capture_continuation(),
            look_at: self.camera.look_at_modes.capture_continuation(),
            display: self
                .application
                .native_display
                .capture_continuation(client_frame(self))?,
            slave: camera
                .camera_slave_mode
                .as_ref()
                .map(|mode| (mode.thing_template_name.clone(), mode.bone_name.clone())),
            cursor: self.pointer.last_context_cursor.map(str::to_owned),
            // C++ `m_lastGroupSelTime` is a logic frame; unlike wall-clock
            // input ages it serializes exactly, with no clock-epoch skew.
            control_group_click: self
                .selection
                .last_control_group_select
                .map(|(group, frame)| (group, u64::from(frame))),
            camera_position: camera.camera_position,
            camera_target: view.target,
            scripted_camera_constraint_widen: camera.scripted_camera_constraint_widen,
            axes: CameraAxes::capture(camera),
            camera_shake_offset: view.offset,
            camera_shake_rotation: camera.camera_shake_rotation,
            screen_shake_intensity: view.intensity,
            screen_shake_angle_cos: view.cosine,
            screen_shake_angle_sin: view.sine,
            script_camera_shakers: camera.script_camera_shakers.clone(),
            camera_follow_factor: camera.camera_follow_factor,
            input: CameraInput::capture(self),
            frame_counter: self.clock.frame_counter,
            ages: InputAges::capture(self, now)?,
        })
    }

    pub(crate) fn capture_native_camera_continuation(
        &self,
    ) -> Result<NativeCameraContinuation, String> {
        let camera = &self.game_logic.view.session_view.camera;
        let continuation = NativeCameraContinuation(
            self.capture_native_camera_fields()?,
            NativeCameraExtras {
                fps_limiter: (
                    self.clock.fps_limiter.enabled(),
                    self.clock.fps_limiter.rate(),
                ),
                rotation_timing: camera.rotation,
                rotation_registers: camera.rotation_registers.capture(),
                #[cfg(feature = "game_client")]
                filter: Some((
                    camera.native_filter_scroll,
                    camera.native_filter_previous_target,
                )),
                #[cfg(not(feature = "game_client"))]
                filter: None,
                completed_view: camera.view_matrix,
                camera_settings: camera.settings,
                clip_policy: camera.clip_policy,
                shake_policy: camera.shake_policy,
                follow_snap_immediate: camera.camera_follow_snap_immediate,
                constraints: camera.constraints,
                planned_orders: SavedPlans::capture(&self.orders.planned_orders),
                #[cfg(feature = "game_client")]
                production_loops: self
                    .orders
                    .production_loops
                    .capture(
                        &self.game_logic,
                        (
                            self.render.host_direct_visual_world_epoch,
                            self.current_player_id,
                        ),
                    )
                    .map_or(
                        ProductionContinuation::Empty,
                        ProductionContinuation::Repeat,
                    ),
                #[cfg(not(feature = "game_client"))]
                production_loops: ProductionContinuation::Empty,
                #[cfg(gpui_menu_native)]
                blueprints: self
                    .capture_pending_plans()
                    .map_or(BlueprintContinuation::Empty, BlueprintContinuation::Plans),
                #[cfg(not(gpui_menu_native))]
                blueprints: BlueprintContinuation::Empty,
            },
        );
        continuation.validate()?;
        Ok(continuation)
    }

    pub(crate) fn admit_camera_continuation(&mut self, continuation: NativeCameraContinuation) {
        #[cfg(feature = "game_client")]
        {
            let (scroll, previous_target) = continuation.1.filter.unwrap_or_default();
            let camera = &mut self.game_logic.view.session_view.camera;
            camera.native_filter_scroll = scroll;
            camera.native_filter_previous_target = previous_target;
        }
        let completed_view = continuation.completed_view();
        let camera = &mut self.game_logic.view.session_view.camera;
        camera.shake_policy = continuation.1.shake_policy;
        camera.clip_policy = continuation.1.clip_policy;
        camera.settings = continuation.1.camera_settings;
        camera.constraints = continuation.1.constraints;
        self.orders.planned_orders = continuation.1.planned_orders.restore(&self.game_logic);
        #[cfg(feature = "game_client")]
        if let ProductionContinuation::Repeat(loops) = continuation.1.production_loops {
            self.orders.production_loops = loops.restore(
                &self.game_logic,
                (
                    self.render.host_direct_visual_world_epoch,
                    self.current_player_id,
                ),
            );
        }
        #[cfg(gpui_menu_native)]
        if let BlueprintContinuation::Plans(plans) = continuation.1.blueprints {
            self.restore_pending_plans(plans);
        }
        let camera = &mut self.game_logic.view.session_view.camera;
        camera.camera_follow_snap_immediate = continuation.1.follow_snap_immediate;
        let state = continuation.0;
        let now = Instant::now();
        state.admit_session_camera_fields(camera);
        camera.rotation_registers =
            crate::presentation_frame::camera::registers::RotationRegisters::restore(
                continuation.1.rotation_registers,
            );
        camera.rotation = continuation.1.rotation_timing;

        self.camera.look_at_modes.admit_continuation(state.look_at);
        self.application
            .native_display
            .admit_continuation(state.display, client_frame(self));

        self.pointer.last_context_cursor = state.cursor.as_deref().and_then(cursor_name);
        self.selection.last_control_group_select = state
            .control_group_click
            .map(|(group, frame)| (group, frame.min(u64::from(u32::MAX)) as u32));

        self.game_logic
            .view
            .session_view
            .admit(crate::presentation_frame::SessionViewState {
                target: state.camera_target,
                intensity: state.screen_shake_intensity,
                cosine: state.screen_shake_angle_cos,
                sine: state.screen_shake_angle_sin,
                offset: state.camera_shake_offset,
            })
            .expect("native CameraState was validated before commitment");
        let (enabled, rate) = continuation.1.fps_limiter;
        self.clock.fps_limiter.restore_continuation(enabled, rate);

        state.input.admit(self);
        self.clock.frame_counter = state.frame_counter;
        state.ages.admit(self, now);
        self.reconcile_camera_cursor_after_restore();
        self.rebuild_tactical_projection();
        // Fast camera steps can change axes without committing the visible view.
        // Restore the completed semantic pose independently; never infer timers
        // or the fixed map basis from the saved eye.
        self.game_logic.view.session_view.camera.view_matrix = completed_view;
    }
}
