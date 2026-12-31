#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;

pub(super) fn mouse_wheel_delta_y(delta: &winit::event::MouseScrollDelta) -> f32 {
    use winit::event::MouseScrollDelta;

    match delta {
        MouseScrollDelta::LineDelta(_, y) => *y,
        MouseScrollDelta::PixelDelta(pos) => pos.y as f32 / 100.0,
    }
}

pub(super) fn mouse_wheel_has_vertical_delta(delta: &winit::event::MouseScrollDelta) -> bool {
    mouse_wheel_delta_y(delta) != 0.0
}

pub(super) fn mouse_wheel_detents(delta: &winit::event::MouseScrollDelta) -> f32 {
    match delta {
        // Winit Windows LineDelta is raw WM_MOUSEWHEEL delta / 120. C++
        // Mouse::createStreamMessages divides each event's integer raw delta
        // by 120, truncating toward zero (Mouse.cpp:794-801).
        winit::event::MouseScrollDelta::LineDelta(_, delta_y) => delta_y.trunc(),
        // PixelDelta is a platform-specific Main extension; retain its prior
        // normalization and rounding policy without claiming CPP parity.
        winit::event::MouseScrollDelta::PixelDelta(pos) => {
            let delta_y = pos.y as f32 / 100.0;
            if delta_y == 0.0 {
                0.0
            } else if delta_y.abs() < 0.5 {
                delta_y.signum()
            } else {
                delta_y.round()
            }
        }
    }
}

/// Preserve fractional trackpad distances across event coalescing. One
/// physical wheel notch or forty logical points changes scale by a factor of 1.1.
fn modern_zoom_steps(delta: &winit::event::MouseScrollDelta) -> f32 {
    match delta {
        winit::event::MouseScrollDelta::LineDelta(_, lines) => -lines,
        winit::event::MouseScrollDelta::PixelDelta(point) => -point.y as f32 / 40.,
    }
}

/// Ctrl+arrows cycle the selection. A focus jump must not start a
/// simultaneous camera pan or break an existing follow lock.
fn modern_arrow_pan(up: bool, down: bool, left: bool, right: bool, ctrl: bool) -> bool {
    !ctrl && (up != down || left != right)
}

/// Apply the same speed correction to corners and diagonal key chords.
/// Keep each axis' configured speed and the direction of travel.
fn modern_pan_step(step: Vec2) -> Vec2 {
    if step.x != 0. && step.y != 0. {
        step * std::f32::consts::FRAC_1_SQRT_2
    } else {
        step
    }
}

// Relative scroll uses the ground scale at the view centre. Measure
// each axis over a fixed span so hills at the cursor, tiny deltas and
// event coalescing cannot change the gain within a gesture.
fn scroll_pan(
    view: Mat4,
    projection: Mat4,
    viewport: (f32, f32),
    height: f32,
    dx: f32,
    dy: f32,
) -> Option<Vec3> {
    let (x, y) = (viewport.0 * 0.5, viewport.1 * 0.5);
    let axis = |a, b| terrain_drag(view, projection, viewport, height,
        (x - a, y - b), (x + a, y + b));
    let delta = (axis(8., 0.)? * dx + axis(0., 8.)? * dy) / 16.;
    (delta.is_finite() && delta != Vec3::ZERO).then_some(delta)
}

/// Translating the camera by the difference between two ray intersections
/// keeps the grabbed terrain point under the cursor at any heading or zoom.
/// Both rays use one horizontal plane so bumps cannot change the drag speed.
fn terrain_drag(
    view: Mat4,
    projection: Mat4,
    viewport: (f32, f32),
    plane: f32,
    previous: (f32, f32),
    current: (f32, f32),
) -> Option<Vec3> {
    let (w, h) = viewport;
    if w <= 0. || h <= 0. || previous == current {
        return None;
    }
    // Intersect both rays relative to the eye. Inverting a combined
    // projection and large world translation loses subpixel drag distances.
    let camera_to_world = view.inverse();
    let clip_to_eye = projection.inverse();
    let plane = plane - camera_to_world.w_axis.y;
    let hit = |pixel| {
        // Trackpad motion can start outside the viewport even when the
        // pointer is stationary at an edge. Preserve the entire displacement.
        let (near, far) = unproject_ray_with_inverse(clip_to_eye, pixel, w, h)?;
        let ray = camera_to_world.transform_vector3(far - near);
        let near = camera_to_world.transform_vector3(near);
        let t = (plane - near.y) / ray.y;
        (ray.y < -PICK_RAY_EPSILON && (0.0..=1.0).contains(&t))
            .then_some(near + ray * t)
    };
    let delta = hit(previous)? - hit(current)?;
    Some(Vec3::new(delta.x, 0., delta.z))
}

#[cfg(feature = "game_client")]
impl super::super::native_frame_receiver::DrawView {
    /// Preview one coalesced drag from the original displayed view. The
    /// receiving world still handles the queued input and its side effects.
    pub(in crate::cnc_game_engine) fn preview_grab(
        &mut self,
        from: (f32, f32),
        to: (f32, f32),
        plane: f32,
    ) -> bool {
        let camera = &mut self.camera;
        if camera.camera_slave_mode.is_some() || camera.constraint_bounds().is_none() {
            return false;
        }
        let (x, y) = camera.viewport.origin();
        let (w, h) = camera.viewport.size();
        let local = |(px, py): (f32, f32)| (px - x as f32, py - y as f32);
        let Some(delta) = terrain_drag(
            camera.view_matrix, camera.projection_matrix, (w as f32, h as f32),
            plane, local(from), local(to),
        ) else { return false };
        if !delta.is_finite() || delta.length_squared() <= f32::EPSILON {
            return false;
        }
        let target = camera.constrain_target_if_cached(self.target + delta);
        if !target.is_finite() || target == self.target {
            return false;
        }
        self.target = target;
        camera.commit_orbit_pose(target, self.impulse);
        true
    }
}

/// Distance needed to fit a sphere inside the narrower dimension of the
/// perspective frustum. Leave room for overhead labels and selection rings.
fn framing_distance(projection: Mat4, radius: f32) -> f32 {
    let focal = projection.x_axis.x.abs().max(projection.y_axis.y.abs());
    radius * (focal / 0.82).hypot(1.)
}

/// The original ViewLocation stores zoom but not the height controller's
/// goal. Recover it against the bookmarked terrain so the next idle frame
/// does not ease back to the height of the view we just left.
fn modern_bookmark_height(
    camera: &mut crate::cnc_game_engine::camera_height::CameraHeight,
    zoom: f32,
    terrain: f32,
    (min, max): (f32, f32),
) {
    camera.admit_restored_pose_height(zoom, terrain);
    camera.set_height(camera.desired(), min, max * MODERN_ZOOM_LIMIT);
}

/// C++ `InGameUI::createCommandHint` `MSG_DO_MOVETO_HINT` cursor sub-case
/// (`InGameUI.cpp:2595-2607`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MoveToHintCursorClass {
    GenericInvalid,
    Selecting,
    MoveTo,
}

impl CnCGameEngine {
    pub(in crate::cnc_game_engine) fn modern_camera_enabled(&self) -> bool {
        #[cfg(gpui_menu_native)]
        {
            self.application.gpui_menu.as_ref().is_some_and(|host| host.in_process_mode && host.modern_camera)
        }
        #[cfg(not(gpui_menu_native))]
        false
    }

    pub(in crate::cnc_game_engine) fn modern_setting(&self, key: &str, fallback: i32) -> i32 {
        #[cfg(gpui_menu_native)]
        if let Some(host) = self.application.gpui_menu.as_ref().filter(|h| h.in_process_mode &&
            (h.modern_camera || crate::cnc_game_engine::gpui_menu_host::play_options::independent_of_camera(key))) {
            return host.play_value(key);
        }
        let _ = key;
        fallback
    }

    // Ctrl+Shift+A temporarily inverts the profile default. The permanent
    // attack-move preference should never strand an unarmed builder.
    pub(super) fn default_attack_move(&self, selected: &[crate::command_system::PresentationSelectedUnitHint]) -> bool {
        self.orders.sticky_auto_attack ^ (self.modern_setting("ModernAttackMove", 0) == 1
            && selected.iter().any(|unit| unit.is_alive && unit.can_move && unit.can_attack))
    }

    pub(super) fn drag_threshold(&self) -> f32 {
        self.modern_setting("ModernDrag", 0) as f32
    }

    /// Accepting Legacy while zoomed out should ease back to the map limit
    /// even before the next wheel gesture. Never reset a scripted view.
    pub(in crate::cnc_game_engine) fn restore_legacy_camera_height_limit(&mut self) {
        if !matches!(self.transition.current_state, GameState::InGame | GameState::Paused)
            || self.presentation_or_boot_in_replay_game()
            || !self.lookat_input_enabled()
            || !self.host_camera_movement_finished()
            || !self.game_logic.camera_movement_finished()
            || self.game_logic.cinematic_letterbox()
        {
            return;
        }
        let camera = &mut self.game_logic.view.session_view.camera;
        let (min, max) = camera.settings.bounds();
        if camera.camera_slave_mode.is_none() && camera.native_camera.zoom_limited()
            && camera.native_camera.desired() > max
        {
            camera.native_camera.set_height(max, min, max);
            camera.invalidate_constraints();
        }
    }

    pub(in crate::cnc_game_engine) fn can_batch_pan(&self) -> bool {
        self.pointer.is_rmb_scrolling && self.pointer.rmb_deselect_down_screen.is_none()
            && !self.pointer.is_mmb_rotating && !self.selection.is_dragging
            && self.camera.look_at_modes.formation_drag.is_none()
            && self.orders.pending_structure_placement.is_none() && self.orders.pending_map_command.is_none()
            && self.modern_camera_enabled()
    }

    #[cfg(gpui_menu_native)]
    pub(in crate::cnc_game_engine) fn terrain_grab_at(
        &self,
        to: (f32, f32),
    ) -> Option<super::super::match_owner::TerrainGrab> {
        self.can_batch_pan().then_some(super::super::match_owner::TerrainGrab {
            from: self.pointer.rmb_scroll_anchor?,
            to,
            plane: self.camera.look_at_modes.grab_plane,
        })
    }

    fn drag_terrain_to_cursor(&mut self) {
        let Some(previous) = self.pointer.rmb_scroll_anchor else { return };
        if previous == self.pointer.mouse_position
            || !matches!(self.transition.current_state, GameState::InGame | GameState::Paused)
            || !self.lookat_input_enabled()
            || self.game_logic.cinematic_letterbox()
            || self.game_logic.view.session_view.camera.camera_slave_mode.is_some()
        {
            return;
        }
        // The click tolerance is shared with selection. Once the drag starts,
        // returning to the press pixel must never fire a right-click command.
        if let Some((x, y)) = self.pointer.rmb_deselect_down_screen {
            if (self.pointer.mouse_position.0 - x).abs().max((self.pointer.mouse_position.1 - y).abs()) <= self.drag_threshold() {
                return;
            }
            self.pointer.rmb_deselect_down_screen = None;
        }
        if self.camera.look_at_modes.formation_drag.is_some() {
            return;
        }
        self.pointer.rmb_scroll_anchor = Some(self.pointer.mouse_position);
        self.pan_between(previous, self.pointer.mouse_position, self.camera.look_at_modes.grab_plane);
    }

    fn pan_between(&mut self, from: (f32, f32), to: (f32, f32), plane: f32) {
        let camera = &self.game_logic.view.session_view.camera;
        if let Some(delta) = terrain_drag(
            camera.view_matrix, camera.projection_matrix, self.tactical_viewport_size(),
            plane, self.tactical_pointer(from), self.tactical_pointer(to),
        ) {
            self.apply_pan(delta);
        }
    }

    fn modern_navigation_available(&self) -> bool {
        self.modern_camera_enabled()
            && matches!(self.transition.current_state, GameState::InGame | GameState::Paused)
            && self.lookat_input_enabled()
            && !self.game_logic.cinematic_letterbox()
            && self.game_logic.view.session_view.camera.camera_slave_mode.is_none()
    }

    /// GPUI reports logical points, the same units used for world picking.
    pub(in crate::cnc_game_engine) fn modern_pan_pixels(&mut self, dx: f32, dy: f32, plane: Option<f32>) {
        if !self.modern_navigation_available() || !dx.is_finite() || !dy.is_finite()
            || (dx == 0. && dy == 0.)
        {
            return;
        }
        let (x, y) = self.pointer.mouse_position;
        if let Some(height) = plane {
            self.pan_between((x - dx, y - dy), (x, y), height);
        } else {
            let camera = &self.game_logic.view.session_view.camera;
            if let Some(delta) = scroll_pan(camera.view_matrix, camera.projection_matrix,
                self.tactical_viewport_size(), self.game_logic.view.session_view.target.y, dx, dy)
            {
                self.apply_pan(delta);
            }
        }
        self.refresh_modern_pointer();
    }

    fn apply_pan(&mut self, delta: Vec3) {
        if delta.length_squared() <= f32::EPSILON {
            return;
        }
        self.break_camera_follow_lock();
        self.cancel_scripted_camera_from_player_scroll();
        self.clock.render_limit.direct_camera_input();
        self.game_logic.view.session_view.target += delta;
        if let Err(error) = self.set_native_camera_transform() {
            log::error!("camera pan: {error}");
        }
    }

    fn refresh_modern_pointer(&mut self) {
        self.update_mouse_world_position();
        self.update_anchored_placement_from_cursor();
        self.sync_pending_structure_placement_cursor();
        self.sync_context_mouse_cursor();
    }

    fn modern_view(&self) -> (CameraViewLocation, f32) {
        let view = &self.game_logic.view.session_view;
        let camera = &view.camera;
        (CameraViewLocation {
            pos: view.target,
            yaw: camera.camera_yaw_radians,
            pitch: camera.camera_pitch_radians,
            zoom: camera.camera_zoom,
        }, camera.native_camera.desired())
    }

    pub(in crate::cnc_game_engine) fn modern_focus_group(&mut self, position: Vec3) {
        if !self.modern_navigation_available() {
            return;
        }
        self.remember_modern_view();
        self.break_camera_follow_lock();
        self.host_player_look_at(position);
        self.refresh_modern_pointer();
    }

    pub(in crate::cnc_game_engine) fn modern_swap_view(&mut self) {
        if !self.modern_navigation_available() {
            return;
        }
        let Some((saved, height)) = self.camera.look_at_modes.previous_view else { return };
        self.modern_restore_view(saved, Some(height));
    }

    fn remember_modern_view(&mut self) {
        let view = self.modern_view();
        self.camera.look_at_modes.previous_view = Some(view);
        self.camera.look_at_modes.view_history.record(view);
    }

    #[cfg(gpui_menu_native)]
    pub(in crate::cnc_game_engine) fn modern_visit_view(&mut self, forward: bool) {
        if !self.modern_navigation_available() {
            return;
        }
        let current = self.modern_view();
        if let Some((saved, height)) = self.camera.look_at_modes.view_history.visit(current, forward) {
            self.camera.look_at_modes.previous_view = Some(current);
            self.apply_modern_view(saved, Some(height));
        }
    }

    fn modern_restore_view(&mut self, saved: CameraViewLocation, height: Option<f32>) {
        self.remember_modern_view();
        self.apply_modern_view(saved, height);
    }

    fn apply_modern_view(&mut self, saved: CameraViewLocation, height: Option<f32>) {
        self.break_camera_follow_lock();
        self.cancel_scripted_camera_from_player_set();
        let terrain = self.native_camera_terrain_height_around(saved.pos).unwrap_or(0.);
        let view = &mut self.game_logic.view.session_view;
        view.target = saved.pos;
        let camera = &mut view.camera;
        let (min, max) = camera.settings.bounds();
        camera.camera_yaw_radians = saved.yaw;
        camera.camera_pitch_radians = saved.pitch;
        camera.camera_zoom = saved.zoom;
        if let Some(height) = height {
            camera.native_camera.set_height(height, min, max * MODERN_ZOOM_LIMIT);
        } else {
            modern_bookmark_height(&mut camera.native_camera, saved.zoom, terrain, (min, max));
        }
        camera.invalidate_constraints();
        camera.scripted_camera_constraint_widen = None;
        if let Err(error) = self.set_native_camera_transform() {
            log::error!("restore camera view: {error}");
        }
        self.refresh_modern_pointer();
    }

    pub(in crate::cnc_game_engine) fn modern_follow_unit(&mut self) {
        if !self.modern_navigation_available() {
            return;
        }
        if self.presentation_or_boot_camera_follow_active() || self.camera.tracking_selection {
            self.break_camera_follow_lock();
            return;
        }
        let Some(id) = self.ui_selection_seed_id() else { return };
        let Some(frame) = self.last_presentation_frame.as_ref() else { return };
        if !frame.objects.iter().any(|unit| unit.id == id && frame.is_owned_by_local(unit)
            && !unit.destroyed && !unit.drawable_hidden && unit.occupants.contained_by.is_none())
        {
            return;
        }
        self.remember_modern_view();
        self.host_set_camera_follow_object(Some(id));
    }

    /// Use the frozen presentation so a camera shortcut cannot reveal
    /// hidden units, passengers, or the position of a lost contact.
    pub(in crate::cnc_game_engine) fn modern_frame_units(&mut self, selection_only: bool) {
        if !self.modern_navigation_available() {
            return;
        }
        let Some(frame) = self.last_presentation_frame.as_ref() else { return };
        let selected = selection_only.then(|| {
            self.ui_selected_ids(self.current_player_id)
                .into_iter()
                .collect::<std::collections::HashSet<_>>()
        });
        let mut members = Vec::new();
        let mut low = Vec3::splat(f32::INFINITY);
        let mut high = -low;
        for unit in &frame.objects {
            let include = if let Some(selected) = &selected {
                selected.contains(&unit.id)
                    && !unit.destroyed
                    && !unit.drawable_hidden
                    && unit.occupants.contained_by.is_none()
                    && !frame.box_pick_hides_non_local(unit)
                    && unit.position.is_finite()
            } else {
                super::super::selection::modern_local_focus_target(frame, unit)
            };
            if !include {
                continue;
            }
            let extent = Vec3::splat(unit.bounds.selection_radius.max(1.));
            members.push((unit.position, extent.x));
            low = low.min(unit.position - extent);
            high = high.max(unit.position + extent);
        }
        if !low.is_finite() || !high.is_finite() {
            return;
        }
        let center = (low + high) * 0.5;
        let camera = &self.game_logic.view.session_view.camera;
        let native = &camera.native_camera;
        let (min, max) = camera.settings.bounds();
        let limit = max * MODERN_ZOOM_LIMIT;
        let (eye, look) = native.basis().pose(
            center, native.default_zoom(center.y, limit),
            camera.camera_pitch_radians, camera.camera_yaw_radians,
        );
        let Some(axis) = (eye - look).try_normalize() else { return };
        if axis.y <= 0.001 {
            return;
        }
        // Center the actual units, even on a plateau above the camera's
        // reference plane. The native transform still enforces map edges.
        let target = center + axis * ((look.y - center.y) / axis.y);
        let Some(terrain) = self.native_camera_terrain_height_around(target) else { return };
        // Fit the occupied spheres, not the empty corners of their outer box.
        let radius = members.into_iter().map(|(pos, r)| center.distance(pos) + r)
            .fold(0_f32, f32::max);
        let distance = framing_distance(camera.projection_matrix, radius);
        let desired_eye = center + axis * distance;
        let eye_at = |height| native.basis().pose(
            target, native.default_zoom(terrain, height),
            camera.camera_pitch_radians, camera.camera_yaw_radians,
        ).0.y;
        let fraction = (desired_eye.y - eye_at(min)) / (eye_at(limit) - eye_at(min));
        if !fraction.is_finite() {
            return;
        }
        let goal = min + (limit - min) * fraction.clamp(0., 1.);
        self.remember_modern_view();
        self.break_camera_follow_lock();
        self.cancel_scripted_camera_from_player_set();
        let view = &mut self.game_logic.view.session_view;
        view.target = target;
        let camera = &mut view.camera;
        camera.camera_zoom = camera.native_camera.set_zoom_to_default(terrain, goal);
        camera.invalidate_constraints();
        camera.scripted_camera_constraint_widen = None;
        if let Err(error) = self.set_native_camera_transform() {
            log::error!("frame units: {error}");
        }
        self.refresh_modern_pointer();
    }

    pub(in crate::cnc_game_engine) fn modern_reset_zoom(&mut self) {
        let camera = &self.game_logic.view.session_view.camera;
        let steps = (camera.settings.maximum() / camera.native_camera.desired()).log(1.1);
        self.modern_zoom_at_cursor(steps);
    }

    pub(in crate::cnc_game_engine) fn modern_zoom_at_cursor(&mut self, steps: f32) {
        if !self.modern_navigation_available() || !steps.is_finite() || steps == 0. {
            return;
        }
        let anchor = self.pointer.mouse_cursor_seen
            .then(|| self.mouse_world_position_at_screen(self.pointer.mouse_position))
            .flatten();
        self.clock.render_limit.cancel_wheel();
        self.apply_zoom_step(steps, anchor);
    }

    pub(in crate::cnc_game_engine) fn present_wheel_zoom(&mut self, now: crate::platform::MonotonicInstant) {
        // Leave the unspent delta and its cursor anchor for the live camera.
        if self.game_logic.is_simulating() {
            return;
        }
        if let Some((steps, anchor)) = self.clock.render_limit.take_wheel(now) {
            if self.modern_navigation_available() {
                self.apply_zoom_step(steps, anchor);
            } else {
                self.clock.render_limit.cancel_wheel();
            }
        }
    }

    fn apply_zoom_step(&mut self, steps: f32, anchor: Option<glam::Vec3>) {
        let before = self.game_logic.view.session_view.camera.camera_zoom;
        let terrain = self.native_camera_terrain_height_around(self.game_logic.view.session_view.target)
            .unwrap_or(0.);
        if let Err(error) = self.with_native_camera_input_effects(|world, effects, mut input| {
            input.modern_zoom(steps, anchor, terrain, world, effects)
        }) {
            log::error!("camera zoom: {error}");
            return;
        }
        if before == self.game_logic.view.session_view.camera.camera_zoom {
            return;
        }
        self.break_camera_follow_lock();
        self.clock.render_limit.snap_camera();
        // The anchor correction can move the view center uphill. Rebase
        // the height goal at the final constrained target to avoid drift.
        if let Some(ground) = self.native_camera_terrain_height_around(self.game_logic.view.session_view.target) {
            let camera = &mut self.game_logic.view.session_view.camera;
            if ground != terrain {
                let (min, max) = camera.settings.bounds();
                let adjusted = camera.native_camera.desired() + terrain - ground;
                camera.native_camera.set_height(adjusted, min, max * MODERN_ZOOM_LIMIT);
            }
        }
        self.camera.look_at_modes.lookat_stamp_mouse_activity(self.game_logic.get_current_frame() as u32);
        self.refresh_modern_pointer();
    }

    pub(in crate::cnc_game_engine) fn handle_mouse_wheel(
        &mut self,
        delta: &winit::event::MouseScrollDelta,
    ) {
        let delta_y = mouse_wheel_delta_y(delta);

        // C++ Mouse.cpp emits no MSG_RAW_MOUSE_WHEEL for raw wheelPos == 0.
        // In particular, horizontal-only and signed-zero vertical events do
        // not stamp mouse activity, inject into GameClient, or stop scrolling.
        if !mouse_wheel_has_vertical_delta(delta) {
            return;
        }

        // C++ LookAtXlat.cpp:335 stamps m_lastMouseMoveFrame on every wheel.
        self.camera.look_at_modes
            .lookat_stamp_mouse_activity(self.game_logic.get_current_frame() as u32);

        #[cfg(feature = "game_client")]
        self.inject_game_client_mouse_scroll(delta_y);

        // C++ LookAtXlat wheel -> View::zoomIn/Out: HAG +/- 10wu per detent,
        // W3DView clamps to GameData Min/MaxCameraHeight when zoomLimited.
        let modern = self.modern_camera_enabled();
        let (admitted, result) = if modern {
            let steps = modern_zoom_steps(delta) * self.modern_setting("ModernWheel", 100) as f32 / 100.;
            if matches!(delta, winit::event::MouseScrollDelta::LineDelta(..))
                && self.modern_navigation_available() && steps.is_finite() && steps != 0.
            {
                let anchor = self.pointer.mouse_cursor_seen
                    .then(|| self.mouse_world_position_at_screen(self.pointer.mouse_position)).flatten();
                // Respond immediately, then ease out around the same terrain point.
                self.clock.render_limit.queue_wheel(steps * 0.80, anchor, crate::platform::MonotonicInstant::now());
                self.apply_zoom_step(steps * 0.20, anchor);
            } else {
                self.modern_zoom_at_cursor(steps);
            }
            (false, Ok(()))
        } else {
            self.with_native_camera_input_effects(|world, effects, mut input| {
                input.delivered_wheel(delta, world, effects)
            })
        };
        if let Err(error) = result {
            log::error!("receiving wheel camera setters: {error}");
        }
        if admitted && matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            self.clock.render_limit.snap_camera();
            self.update_mouse_world_position();
            self.sync_context_mouse_cursor();
        }

        // Trackpad momentum can span many frames. Let the normal pan
        // resolver handle button-up, key-up and edge exit. Stopping on
        // each wheel event interrupts held keys and drops drag capture.
        if modern {
            return;
        }

        // C++ LookAtXlat.cpp:333-358 MSG_RAW_MOUSE_WHEEL falls through into
        // MSG_META_OPTIONS and stopScrolling() — abort RMB / key / edge pan.
        if self.pointer.is_rmb_scrolling {
            self.stop_rmb_lookat_scroll();
        }
        // C++ stopScrolling unlocks KEY/SCREENEDGE immediately, not next tick.
        self.set_lookat_scroll_mouse_lock(false);
        let modes = &mut self.camera.look_at_modes;
        modes.scroll_type = LookAtScrollType::None;
        modes.wheel_stopped_scroll = true;
    }

    /// C++ GameLogicDispatch.cpp:1970-1984 deselectAllDrawables + selectDrawable.
    fn remirror_host_replay_observer_selection(&mut self, player_index: i32) {
        if !self.receiving_replay_camera_for_player(player_index) {
            return;
        }
        let selected = self.game_logic.player_selected_objects(player_index as u32);
        self.host_mirror_owned_selection(player_index as u32, selected);
    }

    fn remirror_host_replay_selection(&mut self, player_index: i32) {
        self.remirror_host_replay_observer_selection(player_index);
    }

    pub(in crate::cnc_game_engine) fn update_camera(&mut self, dt: f32) {
        self.sync_letterbox_os_cursor_visibility();
        if !self.lookat_input_enabled() {
            // C++ LookAtXlat.cpp:270-274: input disabled stops any scroll.
            if self.pointer.is_rmb_scrolling {
                self.stop_rmb_lookat_scroll();
            }
            self.set_lookat_scroll_mouse_lock(false);
            self.camera.look_at_modes.scroll_type = LookAtScrollType::None;
        }
        // C++ LookAt keyboard scroll uses arrows (not WASD). Tokens must stay

        let logic_frames_per_second =
            game_engine::common::game_common::LOGICFRAMES_PER_SECOND as f32;
        let input_rules = self.game_logic.camera_input_rules();
        let horizontal_scroll_speed_factor = input_rules.horizontal_scroll_speed_factor;
        let vertical_scroll_speed_factor = input_rules.vertical_scroll_speed_factor;
        let keyboard_scroll_factor = self.control.ui_manager.camera_keyboard_scroll_factor(input_rules);
        const SCROLL_AMT: f32 = 100.0;
        self.camera.look_at_modes.lookat_note_mouse_moved(
            self.game_logic.get_current_frame() as u32,
            self.pointer.mouse_position,
        );
        let scroll_dt = dt.max(0.0).min(2.0 / logic_frames_per_second);
        let scroll_step = SCROLL_AMT * keyboard_scroll_factor * scroll_dt * logic_frames_per_second;
        let input_enabled = self.lookat_input_enabled();
        // Only the legacy panel is modal. A visible Diplomacy.wnd leaves
        // unconsumed arrow keys available (LookAtXlat.cpp:147-187).
        let ui_modal = self.control.chat_panel.is_open() || self.control.diplomacy_panel.is_active();
        let key_up = self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::ArrowUp));
        let key_down = self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::ArrowDown));
        let key_left = self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::ArrowLeft));
        let key_right = self
            .keyboard.keys_pressed
            .contains(&Key::Named(NamedKey::ArrowRight));
        // C++ LookAtXlat RAW_KEY: no Ctrl/Shift/Alt gate.
        let modern = self.modern_camera_enabled();
        let key_dirs = input_enabled && !ui_modal && if modern {
            let ctrl = self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Control));
            modern_arrow_pan(key_up, key_down, key_left, key_right, ctrl)
        } else {
            key_up || key_down || key_left || key_right
        };
        let (mut edge_dx, mut edge_dy) = (0.0f32, 0.0f32);
        // Edge scrolling (C++ LookAt.cpp / LookAtXlat.cpp:267-291):
        // input enabled, !windowed, 3px TheDisplay band. Shell only skips RAW_KEY.
        // Chat/diplomacy/GameState never gate SCREENEDGE (score/diplomacy still pan).
        let edge_speed = self.modern_setting("ModernEdges", 100) as f32 / 100.;
        let edge_allowed = input_enabled
            && edge_speed > 0.
            && (!modern || (!ui_modal && !self.pointer.is_mmb_rotating && !self.pointer.is_rmb_scrolling))
            && !self.application.is_windowed
            && !self.host.headless
            && self.pointer.mouse_cursor_seen;
        if edge_allowed {
            let (mx, my) = self.pointer.mouse_position;
            // C++ LookAtXlat.cpp:267-291 / 427-447 uses TheDisplay getWidth/Height,
            // not the 80% tactical view. Treating tac_h as the bottom edge starts
            // downward pan across the whole command bar.
            let (win_w, win_h) = super::super::types::logical_window_extent_for_mode(&self.application.window, self.host.headless);
            let win_w = win_w as f32;
            let win_h = win_h as f32;
            if mx < EDGE_SCROLL_SIZE {
                edge_dx = -1.0;
            } else if mx >= win_w - EDGE_SCROLL_SIZE {
                edge_dx = 1.0;
            }
            if my < EDGE_SCROLL_SIZE {
                edge_dy = -1.0;
            } else if my >= win_h - EDGE_SCROLL_SIZE {
                edge_dy = 1.0;
            }
        }
        let at_screen_edge = edge_dx != 0.0 || edge_dy != 0.0;
        let prev_scroll = self.camera.look_at_modes.scroll_type;
        let scroll_type = lookat_resolve_scroll_type(
            self.camera.look_at_modes.wheel_stopped_scroll,
            prev_scroll,
            input_enabled,
            self.host_is_selecting(),
            self.pointer.is_rmb_scrolling,
            key_dirs,
            at_screen_edge,
        );
        self.camera.look_at_modes.scroll_type = scroll_type;
        if scroll_type.is_scrolling() && !prev_scroll.is_scrolling() {
            self.break_camera_follow_lock();
        }
        // C++ LookAtXlat.cpp:50-76 setScrolling/stopScrolling: KEY, RMB, and
        // SCREENEDGE all mouse-lock. RMB already engaged in start_rmb; this
        // catches KEY/SCREENEDGE start/stop so WindowXlat keeps hover/RMB/MMB
        // off the HUD (`input.rs` look_at_host_mouse_locked).
        self.set_lookat_scroll_mouse_lock(scroll_type.is_scrolling());
        let mut screen_scroll = Vec2::ZERO;
        if self
            .game_logic
            .view.session_view
            .camera
            .camera_slave_mode
            .is_none()
        {
            match scroll_type {
                LookAtScrollType::Key => {
                    if key_up {
                        screen_scroll.y -= vertical_scroll_speed_factor * scroll_step;
                    }
                    if key_down {
                        screen_scroll.y += vertical_scroll_speed_factor * scroll_step;
                    }
                    if key_left {
                        screen_scroll.x -= horizontal_scroll_speed_factor * scroll_step;
                    }
                    if key_right {
                        screen_scroll.x += horizontal_scroll_speed_factor * scroll_step;
                    }
                }
                LookAtScrollType::ScreenEdge => {
                    let edge_step =
                        SCROLL_AMT * keyboard_scroll_factor * scroll_dt * logic_frames_per_second * edge_speed;
                    screen_scroll.x += edge_dx * horizontal_scroll_speed_factor * edge_step;
                    screen_scroll.y += edge_dy * vertical_scroll_speed_factor * edge_step;
                }
                // A terrain drag runs on delivered cursor events. Repainting
                // with a stationary pointer must never move the camera.
                LookAtScrollType::Rmb if modern => {}
                LookAtScrollType::Rmb => {
                    if let Some(mut anchor) = self.pointer.rmb_scroll_anchor {
                        if self.pointer.move_rmb_scroll_anchor {
                            let (display_w, display_h) =
                                super::super::types::logical_window_extent_for_mode(&self.application.window, self.host.headless);
                            crate::cnc_game_engine::options_bridge::clamp_move_rmb_scroll_anchor(
                                &mut anchor,
                                self.pointer.mouse_position,
                                (display_w as f32, display_h as f32),
                                true,
                            );
                            self.pointer.rmb_scroll_anchor = Some(anchor);
                        }
                        let dx = self.pointer.mouse_position.0 - anchor.0;
                        let dy = self.pointer.mouse_position.1 - anchor.1;
                        let mut offset = Vec2::new(
                            horizontal_scroll_speed_factor * dx,
                            vertical_scroll_speed_factor * dy,
                        );
                        if offset.length_squared() > f32::EPSILON {
                            let direction = offset.normalize();
                            offset.x += horizontal_scroll_speed_factor
                                * direction.x
                                * keyboard_scroll_factor.powi(2);
                            offset.y += vertical_scroll_speed_factor
                                * direction.y
                                * keyboard_scroll_factor.powi(2);
                            screen_scroll += offset * scroll_dt * logic_frames_per_second;
                        }
                    }
                }
                LookAtScrollType::None => {}
            }
        }
        if modern {
            screen_scroll = modern_pan_step(screen_scroll);
        }
        if self.host_camera_movement_finished() {
            if let Some(pose) = self.game_logic.timing.replay_pending.take_camera() {
                if self.receiving_replay_camera_for_player(pose.player_index) {
                    // C++ GameLogicDispatch.cpp:1801-1823 setLocation always applies pitch.
                    if let Err(error) =
                        self.apply_native_camera_location(pose.pos, pose.yaw, pose.pitch, pose.zoom)
                    {
                        log::error!("receiving replay camera location: {error}");
                    }
                    if !self
                        .camera.look_at_modes
                        .lookat_has_mouse_moved_recently(self.game_logic.get_current_frame() as u32)
                    {
                        self.pointer.mouse_position = (pose.pixel.0 as f32, pose.pixel.1 as f32);
                        self.pointer.mouse_cursor_seen = true;
                        #[cfg(feature = "game_client")]
                        if let Some(cursor) = game_client::gui::MouseCursor::from_i32(pose.cursor) {
                            self.control.game_client
                                .in_game_ui_subsystem_mut()
                                .expect("receiving InGameUI initialized")
                                .set_mouse_cursor(cursor);
                        }
                    }
                }
            }
        }
        for op in self.game_logic.timing.replay_pending.take_team_ops() {
            match op {
                crate::command_system::ReplayTeamOp::Create {
                    player_index,
                    slot,
                    ids,
                } => {
                    if self.receiving_replay_camera_for_player(player_index) {
                        self.game_logic
                            .process_player_create_team(player_index as u32, slot, &ids);
                    }
                }
                crate::command_system::ReplayTeamOp::Select { player_index, slot } => {
                    if self.receiving_replay_camera_for_player(player_index) {
                        self.game_logic
                            .process_player_select_team(player_index as u32, slot);
                    }
                    self.remirror_host_replay_selection(player_index);
                }
                crate::command_system::ReplayTeamOp::Add { player_index, slot } => {
                    if self.receiving_replay_camera_for_player(player_index) {
                        self.game_logic
                            .process_player_add_team(player_index as u32, slot);
                    }
                    self.remirror_host_replay_selection(player_index);
                }
            }
        }
        for player_index in self.game_logic.timing.replay_pending.take_selection_remirror() {
            self.remirror_host_replay_observer_selection(player_index);
        }
        // C++ InGameUI.cpp:1836 TheGlobalData->m_keyboardCameraRotateSpeed per frame.
        let rotate_delta = lookat_keyboard_rotate_delta(
            input_rules.keyboard_camera_rotate_speed,
            dt,
            logic_frames_per_second,
        );
        let (left, right, zoom_in, zoom_out) = (
            self.camera.rotate_left_held,
            self.camera.rotate_right_held,
            self.camera.zoom_in_held,
            self.camera.zoom_out_held,
        );
        let zoom_steps = game_engine::common::game_common::LOGICFRAMES_PER_SECOND as f32 * dt;
        let modern_zoom = zoom_in != zoom_out && self.modern_camera_enabled();
        // The key setters run once per client tick. Capture their actual start
        // after any direct gestures, before zoom can replace the cursor anchor.
        let before_keys = ((left != right || zoom_in != zoom_out)
            && !self.pointer.is_mmb_rotating && !self.pointer.is_rmb_scrolling
            && self.game_logic.view.session_view.camera.camera_slave_mode.is_none())
            .then(|| {
                let view = &self.game_logic.view.session_view;
                crate::cnc_game_engine::render_limit::KeyboardView {
                    eye: view.camera.camera_position,
                    target: view.target,
                    view: view.camera.view_matrix,
                    zoom: view.camera.camera_zoom,
                }
            });
        if let Err(error) = self.with_native_camera_input_effects(|world, effects, mut input| {
            input.held_keys(
                left,
                right,
                zoom_in && !modern_zoom,
                zoom_out && !modern_zoom,
                rotate_delta,
                zoom_steps,
                world,
                effects,
            )?;
            Ok::<(), String>(())
        }) {
            log::error!("receiving held camera setters: {error}");
        }
        if modern_zoom {
            self.modern_zoom_at_cursor(if zoom_in { -zoom_steps } else { zoom_steps });
        }
        if let Some(from) = before_keys && from.view != self.game_logic.view.session_view.camera.view_matrix {
            self.clock.render_limit.keyboard_motion(from, self.game_logic.view.session_view.target);
        }

        self.update_camera_tracking_drawable();

        let mut movement = Vec3::ZERO;
        let mut scroll_amount = 0.0f32;
        if self
            .game_logic
            .view.session_view
            .camera
            .camera_slave_mode
            .is_none()
        {
            // Delivered cursor messages own MMB setters; idle redraws do not.
            movement = self.camera_scroll_world_delta(screen_scroll);
            scroll_amount = screen_scroll.length();
        }

        let mut camera_changed = false;

        if movement.length() > 0.0 {
            // C++ W3DView::scrollBy cancels only rotate, not zoom/pitch/path.
            self.cancel_scripted_camera_from_player_scroll();
            self.game_logic.view.session_view.target += movement;
            camera_changed = true;
        }

        // Input is accepted each Client update; view effects wait for the
        // driving display's admission. This value belongs to this operation.
        self.application.native_display.record_camera_scroll(scroll_amount);

        if camera_changed {
            if let Err(error) = self.set_native_camera_transform() {
                log::error!("receiving native input camera transform: {error}");
            }
            if matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
                if modern {
                    // Key and edge panning move the world beneath a still
                    // cursor just like wheel zoom and direct terrain drag.
                    self.refresh_modern_pointer();
                } else {
                    self.update_mouse_world_position();
                    self.sync_context_mouse_cursor();
                }
            }
        }
        if should_emit_host_replay_camera(
            self.transition.current_state,
            self.game_logic.game_mode(),
            self.control.ui_manager.replay_camera_preferences().0,
            self.game_logic
                .timing.replay_pending
                .recorder_owned()
                .is_playback(),
        ) {
            let cursor = {
                #[cfg(feature = "game_client")]
                {
                    self.control.game_client
                        .in_game_ui_subsystem()
                        .expect("receiving InGameUI initialized")
                        .get_mouse_cursor() as i32
                }
                #[cfg(not(feature = "game_client"))]
                {
                    0
                }
            };
            let world = self.game_logic.host_mut();
            world.timing.replay_pending.record_camera_owned(
                crate::command_system::ReplayCameraPose {
                    pos: world.view.session_view.target,
                    yaw: world.view.session_view.camera.camera_yaw_radians,
                    pitch: world.view.session_view.camera.camera_pitch_radians,
                    zoom: world.view.session_view.camera.camera_zoom,
                    cursor,
                    pixel: (self.pointer.mouse_position.0 as i32, self.pointer.mouse_position.1 as i32),
                    player_index: self.current_player_id as i32,
                },
            );
        }
    }

    pub(in crate::cnc_game_engine) fn camera_scroll_world_delta(
        &self,
        screen_scroll: Vec2,
    ) -> Vec3 {
        if screen_scroll.length_squared() <= f32::EPSILON {
            return Vec3::ZERO;
        }

        // C++ W3DView.cpp:1779 scrollBy unprojects the view corner and the
        // scroll offset (SCROLL_RESOLUTION=250, vertical pre-multiplied by the
        // tactical-view aspect) through the live camera, so the world step
        // follows the real FOV and pitch instead of a height heuristic.
        let (view_w, view_h) = self.tactical_viewport_size();
        lookat_scroll_world_delta(
            screen_scroll,
            self.game_logic.view.session_view.camera.view_matrix,
            self.game_logic.view.session_view.camera.projection_matrix,
            (view_w, view_h),
        )
    }

    pub(in crate::cnc_game_engine) fn native_camera_terrain_height_around(
        &self,
        target: Vec3,
    ) -> Option<f32> {
        let presentation = self.last_presentation_frame.as_deref()?;
        super::super::camera_height::height_around(target, |x, z| {
            presentation.world_env.sample_camera_terrain_height(x, z)
        })
    }

    /// Source W3DView::update: max-five terrain and the map's unrotated
    /// offset Z determine zoom. View position is never a second height owner.
    pub(in crate::cnc_game_engine) fn ease_camera_height_above_ground(
        &mut self,
        scroll_amount: f32,
        did_scripted_movement: bool,
    ) -> bool {
        let Some(terrain) =
            self.native_camera_terrain_height_around(self.game_logic.view.session_view.target)
        else {
            return false;
        };
        let rules = self.game_logic.view.session_view.camera.settings.height_rules();
        let use_camera_in_replay = self.control.ui_manager.replay_camera_preferences().1;
        let step = super::super::camera_height::HeightStep {
            terrain,
            paused: self.native_view_is_paused(),
            scrolling: self.camera.look_at_modes.look_at_host_is_scrolling(),
            scroll_amount,
            scripted: did_scripted_movement,
            replay_camera: self.presentation_or_boot_in_replay_game() && use_camera_in_replay,
            rules,
        };
        let camera = &mut self.game_logic.view.session_view.camera;
        camera.native_camera.advance(&mut camera.camera_zoom, step)
    }

    /// C++ InGameUI context cursor residual mapped onto winit CursorIcon.
    ///
    /// Fail-closed vs full Mouse.cpp ANI/CUR assets — uses platform icons with
    /// residual names from `MOUSE_CURSOR_INI_NAME_LIST`.
    pub(in crate::cnc_game_engine) fn sync_context_mouse_cursor(&mut self) {
        // C++ LookAtXlat.cpp:55-70 saves prevCursor for the scroll and restores
        // it on stop; do not overwrite the locked cursor mid KEY/RMB/EDGE pan.
        if self.camera.look_at_modes.look_at_host_mouse_locked() {
            return;
        }
        // C++ SelectionXlat.cpp:425-446 + HintSpy.cpp:26-35 — hover always
        // posts MSG_MOUSEOVER_* even when the cursor icon is unchanged.
        #[cfg(feature = "game_client")]
        if let Err(error) = self.sync_ingame_mouseover_hint() {
            log::error!("receiving hover unavailable: {error}");
            return;
        }
        // C++ InGameUI.cpp:2462 — replayed SELECTING/ARROW stays put until
        // the viewer moves the mouse (LookAtXlat hasMouseMovedRecently).
        if self
            .game_logic
            .timing.replay_pending
            .recorder_owned()
            .is_playback()
            && !self
                .camera.look_at_modes
                .lookat_has_mouse_moved_recently(self.game_logic.get_current_frame() as u32)
        {
            return;
        }
        use winit::window::CursorIcon;
        let (name, icon) = self.resolve_context_cursor_icon();
        if self.pointer.last_context_cursor == Some(name) {
            return;
        }
        self.pointer.last_context_cursor = Some(name);
        self.application.window.set_cursor(icon);
    }

    /// C++ HintSpy::translate MSG_MOUSEOVER_DRAWABLE_HINT / LOCATION_HINT.
    #[cfg(feature = "game_client")]
    fn sync_ingame_mouseover_hint(&mut self) -> Result<(), String> {
        // C++ InGameUI.cpp:2462 — playback keeps SELECTING/ARROW until the
        // viewer moves the mouse (LookAtXlat hasMouseMovedRecently, 1s).
        #[cfg(feature = "game_client")]
        self.control.game_client.feed_look_at_replay_hover_gate(
            self.game_logic
                .timing.replay_pending
                .recorder_owned()
                .is_playback(),
            self.camera.look_at_modes
                .lookat_has_mouse_moved_recently(self.game_logic.get_current_frame() as u32),
        );
        // C++ SelectionXlat.cpp:429 hardcodes getPickTypesForContext(true).
        let hover = self.host_pick_hover_object_at_cursor();
        let game_text = self.control.game_client.ensure_game_text_store();
        let facts = self.receiving_mouseover_facts(hover, &game_text)?;
        match hover {
            Some(id) => self.control.game_client.create_mouseover_hint(
                Some(id.0),
                false,
                self.game_logic.get_frame(),
                &facts,
            ),
            None => self.control.game_client.create_mouseover_hint(
                None,
                true,
                self.game_logic.get_frame(),
                &facts,
            ),
        }
        Ok(())
    }

    /// Via `host_resolve_context_cursor_icon`.
    pub(in crate::cnc_game_engine) fn resolve_context_cursor_icon(
        &self,
    ) -> (&'static str, winit::window::CursorIcon) {
        // Thin wrapper — residual via host helper.
        self.host_resolve_context_cursor_icon()
    }

    pub(in crate::cnc_game_engine) fn host_resolve_context_cursor_icon(
        &self,
    ) -> (&'static str, winit::window::CursorIcon) {
        // Host residual helper.
        use winit::window::CursorIcon;

        // Placement mode.
        if self.orders.pending_structure_placement.is_some() {
            let legal = self
                .game_hud()
                .construction_panel
                .placement_preview()
                .is_legal;
            return if legal {
                ("Build", CursorIcon::Cell)
            } else {
                ("InvalidBuild", CursorIcon::NotAllowed)
            };
        }

        // Pending map command.
        if let Some(kind) = self.orders.pending_map_command.as_ref() {
            return match kind {
                PendingMapCommand::AttackMove => ("AttackMove", CursorIcon::Crosshair),
                PendingMapCommand::Guard(_) => ("Move", CursorIcon::AllScroll),
                PendingMapCommand::SetRallyPoint => ("SetRallyPoint", CursorIcon::Cell),
                PendingMapCommand::CombatDrop(_) => ("CombatDrop", CursorIcon::Move),
                PendingMapCommand::PlaceBeacon => ("PlaceBeacon", CursorIcon::Cell),
                PendingMapCommand::SpecialPower(_)
                | PendingMapCommand::ShortcutSpecialPower { .. } => {
                    ("Target", CursorIcon::Crosshair)
                }
                PendingMapCommand::Weapon(_) => ("Target", CursorIcon::Crosshair),
                PendingMapCommand::UnitAbility(_) => ("Target", CursorIcon::Crosshair),
            };
        }

        // Selection presence prefers engine/presentation freeze.
        let has_selection = !self.ui_selected_ids(self.current_player_id).is_empty();

        let hover = self.find_object_at_cursor(true);
        let ctrl = self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Control));
        let alt = self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Alt));

        if (alt || self.orders.sticky_waypoint_mode) && has_selection {
            return ("Waypoint", CursorIcon::Cell);
        }

        if ctrl && has_selection {
            return if hover.is_some() {
                ("ForceAttackObj", CursorIcon::Crosshair)
            } else {
                ("ForceAttackGround", CursorIcon::Crosshair)
            };
        }

        if !has_selection {
            // Hover friendly selectable → Select residual.
            if let Some(id) = hover {
                let friendly = if let Some(frame) = self.last_presentation_frame.as_ref() {
                    frame
                        .objects
                        .iter()
                        .find(|o| o.id == id)
                        .map(|o| {
                            // Cursor Select residual uses full presentation
                            // selectable legality (sold/unselectable/masked/disabled).
                            frame.is_owned_by_local(o)
                                && crate::unit_control::UnitControlSystem::presentation_is_selectable(
                                    o,
                                )
                        })
                        .unwrap_or(false)
                } else {
                    // Fail-closed without presentation freeze (no find_object dual-read).
                    false
                };
                if friendly {
                    return ("Select", CursorIcon::Pointer);
                }
            }
            return ("Normal", CursorIcon::Default);
        }

        // C++ CommandXlat.cpp:2180-2199 MSG_SET_RALLY_POINT_HINT on empty ground.
        if (hover.is_none() && self.host_selection_can_set_rally())
            || hover.is_some_and(|id| self.rally_shelter(id).is_some())
            || (self.host_selection_can_set_rally() && hover.is_some_and(|id| self.ground_under(id, self.pointer.mouse_world_position, &[]).is_some()))
        {
            return ("SetRallyPoint", CursorIcon::Cell);
        }

        // Has selection: context from CommandSystem residual.
        // Selection via presentation-first ui_selected_ids.
        let selected = self.ui_selected_ids(self.current_player_id);
        let context = crate::command_system::MouseCommandContext {
            world_position: self.pointer.mouse_world_position,
            target_object: hover,
            target_presentation: hover.and_then(|id| self.presentation_target_hint(id)),
            selected_presentation: self.presentation_selected_unit_hints(&selected),
            presentation_box_select_units: Vec::new(),
            presentation_select_similar_units: Vec::new(),
            screen_position: glam::Vec2::new(self.pointer.mouse_position.0, self.pointer.mouse_position.1),
            viewport_size: None,
            world_min: None,
            world_max: None,
            mouse_button: crate::command_system::MouseButton::Right,
            modifier_keys: crate::command_system::ModifierKeys::default(),
            is_drag: false,
            drag_start: None,
            drag_end: None,
            drag_start_world: None,
            drag_end_world: None,
        };
        let mut cmd_sys = crate::command_system::CommandSystem::new();
        // Presentation-only mouse path when frame installed.
        let cmd = cmd_sys.process_mouse_input(
            &context,
            &selected,
            self.current_player_id,
            self.presentation_mouse_game_logic(),
        );
        match cmd.map(|c| c.command_type) {
            Some(crate::command_system::CommandType::AttackObject { target_id }) => {
                // C++ POSSIBLE → ATTACK_OBJECT; POSSIBLE_AFTER_MOVING → OUTRANGE
                // hint. Click still issues AttackObject in both cases.
                let out_of_range =
                    self.last_presentation_frame.as_ref().is_some_and(|frame| {
                        let Some(target) = frame.objects.iter().find(|o| o.id == target_id) else {
                            return false;
                        };
                        let any_weapon = selected.iter().any(|&id| {
                            frame
                                .objects
                                .iter()
                                .find(|o| o.id == id)
                                .is_some_and(|a| a.weapon.present)
                        });
                        any_weapon
                            && !selected.iter().any(|&id| {
                                frame.objects.iter().find(|o| o.id == id).is_some_and(|a| {
                                    presentation_weapon_reaches(a, target.position)
                                })
                            })
                    });
                if out_of_range {
                    ("OutRange", CursorIcon::NotAllowed)
                } else {
                    ("AttackObj", CursorIcon::Crosshair)
                }
            }
            Some(crate::command_system::CommandType::ForceAttackObject { .. }) => {
                ("ForceAttackObj", CursorIcon::Crosshair)
            }
            Some(crate::command_system::CommandType::ForceAttackGround { .. }) => {
                ("ForceAttackGround", CursorIcon::Crosshair)
            }
            Some(crate::command_system::CommandType::Enter { .. }) => {
                ("EnterFriendly", CursorIcon::Copy)
            }
            Some(crate::command_system::CommandType::GetRepaired { .. }) => {
                ("GetRepaired", CursorIcon::Progress)
            }
            Some(crate::command_system::CommandType::Repair { .. }) => {
                ("DoRepair", CursorIcon::Progress)
            }
            Some(crate::command_system::CommandType::GetHealed { .. }) => {
                ("GetHealed", CursorIcon::Progress)
            }
            Some(crate::command_system::CommandType::Dock { .. })
            | Some(crate::command_system::CommandType::Gather { .. }) => {
                ("Dock", CursorIcon::AllScroll)
            }
            Some(crate::command_system::CommandType::Hijack { .. })
            | Some(crate::command_system::CommandType::ConvertToCarbomb { .. })
            | Some(crate::command_system::CommandType::Sabotage { .. }) => {
                ("EnterAggressively", CursorIcon::Copy)
            }
            Some(crate::command_system::CommandType::DisableVehicleHack { .. })
            | Some(crate::command_system::CommandType::StealCashHack { .. })
            | Some(crate::command_system::CommandType::HackerDisableBuilding { .. }) => {
                ("Hack", CursorIcon::Cell)
            }
            Some(crate::command_system::CommandType::OverrideSpecialPowerDestination {
                ..
            }) => ("ParticleUplinkCannon", CursorIcon::Crosshair),
            Some(crate::command_system::CommandType::SetRallyPoint { .. }) => {
                ("SetRallyPoint", CursorIcon::Cell)
            }
            Some(crate::command_system::CommandType::ResumeConstruction { .. }) => {
                ("ResumeConstruction", CursorIcon::Progress)
            }
            Some(crate::command_system::CommandType::CaptureBuilding { .. }) => {
                ("CaptureBuilding", CursorIcon::Cell)
            }
            Some(crate::command_system::CommandType::MoveTo { .. }) => {
                // C++ InGameUI.cpp:2595-2607 MSG_DO_MOVETO_HINT sub-branches:
                // non-selectable drawable under a lone selected structure →
                // GENERIC_INVALID; own selectable (non-mine) → SELECTING;
                // otherwise MOVETO.
                match self.moveto_hint_cursor_class(hover) {
                    MoveToHintCursorClass::GenericInvalid => {
                        ("GenericInvalid", CursorIcon::NotAllowed)
                    }
                    MoveToHintCursorClass::Selecting => ("Select", CursorIcon::Pointer),
                    MoveToHintCursorClass::MoveTo if hover.is_none() && self.modern_camera_enabled()
                        && !self.keyboard.meta_force_move_held && self.default_attack_move(&context.selected_presentation) =>
                        ("AttackMove", CursorIcon::Crosshair),
                    MoveToHintCursorClass::MoveTo if hover.is_none() && self.pointer.use_alternate_mouse
                        && !self.keyboard.meta_force_move_held && self.modern_shift_order() =>
                        ("Waypoint", CursorIcon::Cell),
                    MoveToHintCursorClass::MoveTo => ("Move", CursorIcon::AllScroll),
                }
            }
            Some(crate::command_system::CommandType::AttackMoveTo { .. }) => {
                // C++ InGameUI.cpp:2610-2614 — SELECTING over own selectables,
                // ATTACKMOVETO otherwise (Move carries the residual icon here).
                if matches!(
                    self.moveto_hint_cursor_class(hover),
                    MoveToHintCursorClass::Selecting
                ) {
                    ("Select", CursorIcon::Pointer)
                } else {
                    ("Move", CursorIcon::AllScroll)
                }
            }
            Some(crate::command_system::CommandType::DoSalvage { .. }) => {
                // C++ InGameUI.cpp:2680-2682 — MSG_DO_SALVAGE_HINT → MOVETO
                // unconditionally, with no drawable sub-branches.
                ("Move", CursorIcon::AllScroll)
            }
            Some(crate::command_system::CommandType::AddWaypoint { .. }) => {
                ("Waypoint", CursorIcon::Cell)
            }
            Some(crate::command_system::CommandType::Guard { .. }) => {
                ("Move", CursorIcon::AllScroll)
            }
            _ => {
                if hover.is_some() {
                    ("Select", CursorIcon::Pointer)
                } else {
                    ("Move", CursorIcon::AllScroll)
                }
            }
        }
    }

    /// C++ `InGameUI::createCommandHint` `MSG_DO_MOVETO_HINT` cursor class
    /// (`InGameUI.cpp:2595-2607`). `drawSelectable` is the
    /// `CanSelectDrawable(draw, FALSE)` legality of the drawable under the
    /// cursor (any team); `srcObj` exists only when exactly one drawable is
    /// selected. A `None` hover behaves as a non-selectable target because
    /// the rally branch above already owns the empty-ground case.
    fn moveto_hint_cursor_class(&self, hover: Option<ObjectId>) -> MoveToHintCursorClass {
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return MoveToHintCursorClass::MoveTo;
        };
        let object = hover.and_then(|id| frame.objects.iter().find(|o| o.id == id));
        let draw_selectable = object.is_some_and(|o| {
            !o.destroyed && crate::unit_control::UnitControlSystem::presentation_is_selectable(o)
        });
        if !draw_selectable {
            let selected = self.ui_selected_ids(self.current_player_id);
            let src_is_local_structure = selected.len() == 1
                && selected.first().is_some_and(|src| {
                    frame.objects.iter().any(|o| {
                        o.id == *src
                            && frame.is_owned_by_local(o)
                            && (o.is_structure
                                || crate::presentation_frame::PresentationFrame::object_has_kind(
                                    o,
                                    crate::game_logic::KindOf::Structure,
                                ))
                    })
                });
            return if src_is_local_structure {
                MoveToHintCursorClass::GenericInvalid
            } else {
                MoveToHintCursorClass::MoveTo
            };
        }
        let obj_locally_controlled = object.is_some_and(|o| frame.is_owned_by_local(o));
        // C++ `obj->isKindOf(KINDOF_MINE)` — own mines keep the move cursor.
        let obj_is_mine = object.is_some_and(|o| {
            o.explosives.has_mine
                || crate::presentation_frame::PresentationFrame::object_has_kind(
                    o,
                    crate::game_logic::KindOf::Mine,
                )
        });
        if obj_locally_controlled && !obj_is_mine {
            MoveToHintCursorClass::Selecting
        } else {
            MoveToHintCursorClass::MoveTo
        }
    }

    pub(in crate::cnc_game_engine) fn lookat_input_enabled(&self) -> bool {
        self.host_effective_input_enabled()
    }

    fn host_camera_movement_finished(&self) -> bool {
        self.game_logic
            .view.session_view
            .camera
            .camera_zoom_target
            .is_none()
            && self
                .game_logic
                .view.session_view
                .camera
                .camera_pitch_target
                .is_none()
            && self
                .game_logic
                .view.session_view
                .camera
                .rotation_registers
                .scalar_target()
                .is_none()
    }

    pub(in crate::cnc_game_engine) fn cancel_scripted_camera_from_player_set(&mut self) {
        self.camera.look_at_modes
            .note_scripted_camera_player_cancel(ScriptedCameraPlayerCancel::Set);
        self.game_logic.cancel_scripted_camera_from_player_set();
    }

    pub(in crate::cnc_game_engine) fn cancel_scripted_camera_from_player_look_at(&mut self) {
        self.camera.look_at_modes
            .note_scripted_camera_player_cancel(ScriptedCameraPlayerCancel::LookAt);
        self.game_logic.cancel_scripted_camera_from_player_look_at();
    }

    fn cancel_scripted_camera_from_player_scroll(&mut self) {
        self.game_logic.cancel_scripted_camera_from_player_scroll();
    }

    fn break_camera_follow_lock(&mut self) {
        if self.modern_camera_enabled() {
            self.camera.tracking_selection = false;
        }
        // SetCameraFollow(None) clears receiving lock target and tether play.
        // The native filter resolves its locked Drawable from this same target.
        self.host_set_camera_follow_object(None);
    }

    /// C++ `W3DView.cpp:1224-1247` LOCK_FOLLOW airborne yaw ease.

    /// C++ W3DDisplay.cpp:1883-1900 draws the software cursor then letterbox
    /// bars on top. Live has only the OS cursor, so hide it over the bars.
    fn sync_letterbox_os_cursor_visibility(&mut self) {
        #[cfg(feature = "game_client")]
        {
            if self.camera.look_at_modes.look_at_host_mouse_locked() {
                return;
            }
            let fade = self.control.game_client.letterbox_overlay_fade();
            let enabled = self.control.game_client.letterbox_overlay_enabled();
            let (width, height) = super::super::types::logical_window_extent_for_mode(&self.application.window, self.host.headless);
            let width = width as f32;
            let height = height as f32;
            let plan =
                game_client::display::display_fx::letterbox_plan(width, height, fade, enabled);
            let my = self.pointer.mouse_position.1;
            let over_bar = (plan.draw_top && my < plan.bar_height)
                || (plan.draw_bottom && my >= height - plan.bar_height);
            let hidden = self.camera.look_at_modes.letterbox_os_cursor_hidden;
            if over_bar != hidden {
                self.application.window.set_cursor_visible(!over_bar);
                self.camera.look_at_modes.letterbox_os_cursor_hidden = over_bar;
            }
        }
    }

    /// C++ `LookAtXlat.cpp:50-76` `setScrolling` / `stopScrolling`.
    ///
    /// Every exclusive scroll type (KEY / RMB / SCREENEDGE) mouse-locks the
    /// receiving tactical input so WindowXlat keeps hover,
    /// RMB, and MMB off HUD gadgets. Idempotent: RMB start/stop may already
    /// have applied the same flags.
    fn set_lookat_scroll_mouse_lock(&mut self, locked: bool) {
        if self.camera.look_at_modes.mouse_locked == locked {
            return;
        }
        if locked {
            self.camera.look_at_modes.prev_cursor = self.pointer.last_context_cursor;
            self.camera.look_at_modes.mouse_locked = true;
            // C++ InGameUI.cpp:2797 setMouseCursor(SCROLL).
            self.pointer.last_context_cursor = Some("Scroll");
            self.application.window.set_cursor(winit::window::CursorIcon::AllScroll);
        } else {
            {
                let modes = &mut self.camera.look_at_modes;
                modes.mouse_locked = false;
                // C++ LookAtXlat.cpp:70 TheMouse->setCursor(prevCursor).
                let _prev = modes.prev_cursor.take();
            }
            self.pointer.last_context_cursor = None;
            self.sync_context_mouse_cursor();
        }
    }

    /// C++ `LookAtXlat.cpp:50-62` `setScrolling(SCROLL_RMB)`.
    pub(in crate::cnc_game_engine) fn start_rmb_lookat_scroll(&mut self) {
        self.camera.look_at_modes
            .lookat_stamp_mouse_activity(self.game_logic.get_current_frame() as u32);
        self.pointer.rmb_scroll_anchor = Some(self.pointer.mouse_position);
        self.camera.look_at_modes.grab_plane = self.pointer.mouse_world_position.y;
        // C++ :204-206: start only when `!isSelecting() && !m_isScrolling`.
        if self.host_is_selecting() || self.pointer.is_rmb_scrolling {
            return;
        }
        if self.camera.look_at_modes.scroll_type.is_scrolling() && !self.modern_camera_enabled() {
            return;
        }
        if !self.lookat_input_enabled() {
            return;
        }
        self.camera.look_at_modes.wheel_stopped_scroll = false;
        self.camera.look_at_modes.scroll_type = LookAtScrollType::Rmb;
        self.camera.look_at_modes.formation_drag = self.begin_formation_drag();
        self.pointer.is_rmb_scrolling = true;
        self.break_camera_follow_lock();
        self.set_lookat_scroll_mouse_lock(true);
    }

    /// C++ `LookAtXlat.cpp:65-76` `stopScrolling`.
    pub(in crate::cnc_game_engine) fn stop_rmb_lookat_scroll(&mut self) {
        self.camera.look_at_modes.formation_drag = None;
        self.camera.look_at_modes
            .lookat_stamp_mouse_activity(self.game_logic.get_current_frame() as u32);
        {
            let modes = &mut self.camera.look_at_modes;
            if modes.scroll_type == LookAtScrollType::Rmb {
                modes.scroll_type = LookAtScrollType::None;
            }
        }
        if self.pointer.is_rmb_scrolling
            && matches!(self.transition.current_state, GameState::InGame | GameState::Paused)
        {
            self.update_mouse_world_position();
        }
        self.pointer.is_rmb_scrolling = false;
        self.pointer.rmb_scroll_anchor = None;
        self.set_lookat_scroll_mouse_lock(false);
    }

    /// C++ `LookAtTranslator::resetModes` — drop scroll/rotate/pitch/FOV flags
    /// so a cinematic `doDisableInput` cannot leave the camera stuck.
    pub(in crate::cnc_game_engine) fn apply_look_at_reset_modes(&mut self) {
        if self.pointer.is_rmb_scrolling {
            self.stop_rmb_lookat_scroll();
        }
        // Live host also unlocks KEY/SCREENEDGE so WindowXlat cannot stay
        // suppressed after doDisableInput (C++ resetModes only clears flags).
        self.set_lookat_scroll_mouse_lock(false);
        self.camera.rotate_left_held = false;
        self.camera.rotate_right_held = false;
        self.camera.zoom_in_held = false;
        self.camera.zoom_out_held = false;
        reset_look_at_translator_fields(
            &mut self.camera.look_at_modes,
            &mut self.pointer.is_mmb_rotating,
            &mut self.pointer.mmb_anchor,
            &mut self.pointer.is_rmb_scrolling,
            &mut self.pointer.rmb_scroll_anchor,
        );
    }

    /// C++ `LookAtXlat.cpp:224-233` middle-button down.
    pub(in crate::cnc_game_engine) fn begin_mmb_lookat_rotate(&mut self) {
        if self.camera.look_at_modes.formation_drag.is_some() {
            self.stop_rmb_lookat_scroll();
        }
        let position = self.pointer.mouse_position;
        self.with_native_camera_input_effects(|world, _effects, mut input| {
            input.begin_mmb(position, world)
        });
    }
    /// The cursor event is admitted once; idle update_camera never calls this.
    pub(in crate::cnc_game_engine) fn admit_delivered_camera_cursor(&mut self) {
        if !self.pointer.is_mmb_rotating {
            if self.pointer.is_rmb_scrolling && self.modern_camera_enabled() {
                self.drag_terrain_to_cursor();
            }
            return;
        }
        // Rotation takes precedence when the buttons overlap. Rebase the
        // drag here so releasing MMB cannot apply the same motion twice.
        if self.pointer.is_rmb_scrolling && self.modern_camera_enabled() {
            self.pointer.rmb_scroll_anchor = Some(self.pointer.mouse_position);
            self.pointer.rmb_deselect_down_screen = None;
        }
        let position = self.pointer.mouse_position;
        let in_match = matches!(self.transition.current_state, GameState::InGame | GameState::Paused);
        let enabled = in_match && self.lookat_input_enabled();
        if enabled {
            self.clock.render_limit.snap_camera();
        }
        if let Err(error) = self.with_native_camera_input_effects(|world, effects, mut input| {
            input
                .delivered_cursor(Some(position), in_match, enabled, world, effects)
                .map(|_| ())
        }) {
            log::error!("receiving cursor angle setter: {error}");
        }
    }
    /// Discard both drag and tap state without resetting the camera pose
    /// or interrupting a simultaneous right-button pan.
    #[cfg(feature = "gpui-menu")]
    pub(in crate::cnc_game_engine) fn cancel_mmb_lookat_rotate(&mut self) {
        self.pointer.is_mmb_rotating = false;
        self.pointer.mmb_anchor = None;
        self.camera.look_at_modes.mmb_original_anchor = None;
    }

    /// Source short-MMB two-setter defaults, on the actual receiving Client frame.
    pub(in crate::cnc_game_engine) fn end_mmb_lookat_rotate(&mut self) {
        let position = self.pointer.mouse_position;
        if let Err(error) = self.with_native_camera_input_effects(|world, effects, mut input| {
            input.end_mmb(position, world, effects).map(|_| ())
        }) {
            log::error!("Receiving MMB camera defaults failed: {error}");
        }
    }

    /// C++ `InGameUI::resetCamera` + `W3DView::resetCamera`: keep look-at,
    /// restore default angle/pitch/zoom. Does not retarget the command center.
    pub(in crate::cnc_game_engine) fn reset_camera_pose_in_place(&mut self) {
        // InGameUI.cpp4139–4143: current raw position, one millisecond.
        // resetCamera admits the existing waypoint/zoom/FX-pitch motion; only
        // the original instant path substep runs here, never a View/HAG build.
        let world = self.game_logic.host_mut();
        world.admit_camera_reset_motion(
            crate::game_logic::mission_scripts::CameraResetRequest {
                position: world.view.session_view.target,
                duration_seconds: 0.001,
                ease_in_seconds: 0.,
                ease_out_seconds: 0.,
            },
        );
    }

    /// View::setLocation preserves raw position, then calls the virtual angle,
    /// pitch and zoom setters in order. Each setter performs a real source build;
    /// only zoom invalidates the cache. It is not a LookAt terrain projection.
    fn apply_native_camera_location(
        &mut self,
        position: Vec3,
        yaw: f32,
        pitch: f32,
        zoom: f32,
    ) -> Result<(), String> {
        if !position.is_finite() || !yaw.is_finite() || !pitch.is_finite() || !zoom.is_finite() {
            return Err("nonfinite receiving camera location".into());
        }
        self.game_logic.view.session_view.target = position;
        self.cancel_scripted_camera_from_player_set();
        self.game_logic.view.session_view.camera.camera_yaw_radians = normalize_signed_angle(yaw);
        self.set_native_camera_transform()?;
        self.game_logic.view.session_view.camera.camera_pitch_radians =
            super::super::camera_height::clamp_pitch(pitch);
        self.set_native_camera_transform()?;
        self.game_logic.view.session_view.camera.camera_zoom = clamp_w3d_zoom(zoom);
        self.game_logic.view.session_view.camera.invalidate_constraints();
        self.set_native_camera_transform()?;
        // View::setLocation finishes with virtual forceRedraw. W3DView's
        // override performs another real build using the now-valid cache.
        self.set_native_camera_transform()
    }

    /// C++ `LookAtXlat.cpp:550-587` SAVE_VIEW / VIEW_VIEW full `ViewLocation`.
    pub(in crate::cnc_game_engine) fn save_or_recall_camera_view(&mut self, slot: usize) {
        let save = self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Control));
        self.store_or_apply_camera_view(slot, save);
    }

    /// Explicit SAVE_VIEW (`save`) vs VIEW_VIEW so Keyboard Options remaps
    /// do not depend on the live Ctrl key.
    pub(in crate::cnc_game_engine) fn store_or_apply_camera_view(
        &mut self,
        slot: usize,
        save: bool,
    ) {
        let modern = self.modern_camera_enabled();
        if slot >= 8 || (modern && !self.modern_navigation_available()) {
            return;
        }
        if save {
            let loc = self.modern_view().0;
            self.camera.look_at_modes.views[slot] = Some(loc);
            self.camera.view_bookmarks[slot] = Some(loc.pos);
            let template = self.receiving_game_text("GUI:BookmarkXSet").0;
            let msg = if modern && (template.is_empty() || template.starts_with("MISSING:")) {
                format!("Camera {} saved", slot + 1)
            } else {
                lookat_bookmark_message(&template, slot + 1)
            };
            self.host_push_info_message(&msg);
        } else if let Some(loc) = self.camera.look_at_modes.views[slot] {
            if modern {
                self.modern_restore_view(loc, None);
                return;
            }
            if let Err(error) =
                self.apply_native_camera_location(loc.pos, loc.yaw, loc.pitch, loc.zoom)
            {
                log::error!("receiving bookmark camera location: {error}");
            }
            if matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
                self.update_mouse_world_position();
                self.sync_context_mouse_cursor();
            }
        } else if let Some(pos) = self.camera.view_bookmarks[slot] {
            // Older position-only bookmark: restore look-at, keep current pose extras.
            if modern {
                self.modern_focus_group(pos);
            } else {
                let _ = self.host_center_camera_and_request_focus(pos);
            }
        } else if modern {
            self.host_push_info_message(&format!("Camera {} is empty. Ctrl + F{} saves this view.", slot + 1, slot + 1));
        }
        // C++ View::setLocation no-ops when !m_valid. Unsaved F1-F8 is silent.
    }

    pub(in crate::cnc_game_engine) fn clear_look_at_host_modes(&mut self) {
        self.camera.look_at_modes.previous_view = None;
        self.camera.look_at_modes.view_history = Default::default();
        if self.modern_camera_enabled() {
            // Full match reset only. Temporary camera mode resets keep slots.
            self.camera.look_at_modes.views = [None; 8];
            self.camera.view_bookmarks = [None; 8];
        }
        self.apply_look_at_reset_modes();
    }
}

#[cfg(test)]
mod modern_camera_tests {
    use super::*;

    #[test]
    fn modern_camera_arrow_shortcuts_and_opposing_keys_do_not_pan() {
        for index in 0..4 {
            let [up, down, left, right] = [0, 1, 2, 3].map(|i| i == index);
            assert!(modern_arrow_pan(up, down, left, right, false));
            assert!(!modern_arrow_pan(up, down, left, right, true));
        }
        assert!(!modern_arrow_pan(true, true, false, false, false));
        assert!(!modern_arrow_pan(false, false, true, true, false));
        assert!(modern_arrow_pan(true, true, false, true, false));
    }

    #[test]
    fn modern_camera_corners_and_edges_have_equal_pan_speed() {
        for x in [-1., 0., 1.] {
            for y in [-1., 0., 1.] {
                let step = Vec2::new(x, y);
                let actual = modern_pan_step(step);
                assert!(actual.abs_diff_eq(step.normalize_or_zero(), 1e-6));
            }
        }
        let asymmetric = modern_pan_step(Vec2::new(-3., 6.));
        assert_eq!(asymmetric.y, -2. * asymmetric.x);
    }

    #[test]
    fn modern_bookmark_recovers_extended_zoom_over_raised_terrain() {
        use crate::cnc_game_engine::camera_height::{CameraHeight, HeightRules, HeightStep};
        let mut height = CameraHeight::new(500., 45., 0.);
        height.initialize_map(0., 500., 45., 0.);
        height.set_zoom_limited(true);
        height.set_adjustment_enabled(true);
        let mut zoom = height.default_zoom(80., 900.);
        assert!(zoom > W3D_MAX_ZOOM);
        height.set_height(250., 150., 500.);
        modern_bookmark_height(&mut height, zoom, 80., (150., 500.));
        assert!((height.desired() - 900.).abs() < 0.001);
        let step = HeightStep {
            terrain: 80., paused: false, scrolling: false, scroll_amount: 0.,
            scripted: false, replay_camera: false,
            rules: HeightRules {
                min: 150., max: 1250., enforce_max: true, adjust_speed: 0.3, scroll_cutoff: 10.,
            },
        };
        assert!(!height.advance(&mut zoom, step));
    }

    #[test]
    fn modern_camera_framing_preserves_margin_in_portrait_and_widescreen() {
        for aspect in [0.6, 1., 1.78, 3.] {
            let projection = Mat4::perspective_rh(0.9, aspect, 1., 4000.);
            let distance = framing_distance(projection, 50.);
            let mut outer = 0_f32;
            for angle in 0..360 {
                let (x, z) = (angle as f32).to_radians().sin_cos();
                let ndc = projection.project_point3(Vec3::new(x * 50., x * 50., z * 50. - distance));
                outer = outer.max(ndc.x.abs()).max(ndc.y.abs());
            }
            assert!((outer - 0.82).abs() < 0.001);
        }
    }

    #[test]
    fn modern_camera_scroll_is_reversible_and_independent_of_event_batching() {
        let target = Vec3::new(1200., 35., 900.);
        let view = Mat4::look_at_rh(target + Vec3::new(120., 350., 240.), target, Vec3::Y);
        let projection = Mat4::perspective_rh(0.9, 1280. / 720., 1., 4000.);
        let pan = |x, y| scroll_pan(view, projection, (1280., 720.), target.y, x, y).unwrap();
        assert_eq!(pan(-10., 30.), -pan(10., -30.));
        assert!(pan(1., 3.).abs_diff_eq(pan(0.125, 0.375) * 8., 0.0001));
        assert!(pan(32., 0.).abs_diff_eq(terrain_drag(view, projection,
            (1280., 720.), target.y, (624., 360.), (656., 360.)).unwrap(), 0.001));
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn preview_grab_matches_live_camera_after_clamp_and_reversal() {
        use crate::cnc_game_engine::native_frame_receiver::DrawView;
        use crate::presentation_frame::SessionView;

        let bounds = (Vec3::ZERO, Vec3::new(2000., 0., 2000.));
        let mut live = SessionView::default();
        live.camera.viewport.set_rect(96, 32, 512, 384).unwrap();
        live.camera.constraints.recalculate(bounds.0, bounds.1, 30.).unwrap();
        live.camera.camera_yaw_radians = 0.3;
        live.target = Vec3::new(1000., 0., 1000.);
        live.impulse.offset = Vec3::new(1., 0., -2.);
        live.set_camera_transform(bounds, &mut |_| unreachable!()).unwrap();
        let original = DrawView::from_session_view(&live);
        let start = (352., 224.);
        // Coalescing replaces the endpoint. Compute each preview from the
        // same admitted view even if the previous one hit a map edge.
        for end in [(8000., 224.), (306., 250.)] {
            let mut shown = original.clone();
            assert!(shown.preview_grab(start, end, 19.));
            let delta = terrain_drag(
                original.camera.view_matrix, original.camera.projection_matrix,
                (512., 384.), 19., (256., 192.), (end.0 - 96., end.1 - 32.),
            ).unwrap();
            let requested = original.target + delta;
            live.target = requested;
            live.set_camera_transform(bounds, &mut |_| unreachable!()).unwrap();
            assert_eq!(live.target != requested, end.0 == 8000.);
            assert_eq!(shown.target, live.target);
            assert_eq!(shown.camera.camera_position, live.camera.camera_position);
            assert_eq!(shown.camera.view_matrix, live.camera.view_matrix);
            assert_eq!(shown.camera.projection_matrix, original.camera.projection_matrix);
            assert_eq!(shown.camera.projection_matrix, live.camera.projection_matrix);
        }
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn preview_grab_rejects_unavailable_or_stationary_views() {
        use crate::cnc_game_engine::native_frame_receiver::DrawView;
        use crate::game_logic::mission_scripts::CameraSlaveModeRequest;
        use crate::presentation_frame::SessionView;

        let mut live = SessionView::default();
        let bounds = (Vec3::ZERO, Vec3::new(2000., 0., 2000.));
        live.target = Vec3::new(1000., 0., 1000.);
        live.set_camera_transform(bounds, &mut |_| unreachable!()).unwrap();
        let mut shown = DrawView::from_session_view(&live);
        let start = (320., 240.);
        let end = (360., 240.);
        assert!(!shown.preview_grab(start, start, 0.));
        assert!(!shown.preview_grab(start, end, f32::NAN));
        shown.camera.camera_slave_mode = Some(CameraSlaveModeRequest {
            thing_template_name: "Unit".into(), bone_name: "Camera".into(),
        });
        assert!(!shown.preview_grab(start, end, 0.));
        shown.camera.camera_slave_mode = None;
        shown.camera.invalidate_constraints();
        assert!(!shown.preview_grab(start, end, 0.));
        assert_eq!(shown.target, live.target);
        assert_eq!(shown.camera.view_matrix, live.camera.view_matrix);
        assert_eq!(shown.camera.camera_position, live.camera.camera_position);
    }

    #[test]
    fn modern_camera_drag_keeps_ground_under_pointer_at_any_heading() {
        let viewport = (1280., 720.);
        let projection = Mat4::perspective_rh(0.9, 1280. / 720., 1., 4000.);
        let origin = Vec3::new(1000., 35., 1500.);
        for eye in [Vec3::new(0., 350., 360.), Vec3::new(-650., 540., 0.)] {
            let view = Mat4::look_at_rh(origin + eye, origin, Vec3::Y);
            let start = (640., 360.);
            let end = (770., 460.);
            let movement = terrain_drag(view, projection, viewport, origin.y, start, end).unwrap();
            assert_eq!(movement.y, 0.);
            let mid = (654.125, 372.875);
            let drag = |a, b| terrain_drag(view, projection, viewport, origin.y, a, b).unwrap();
            assert!(movement.abs_diff_eq(drag(start, mid) + drag(mid, end), 0.0001));
            assert_eq!(movement, -drag(end, start));
            let across_edge = terrain_drag(view, projection, viewport, origin.y,
                (-128., 360.), (2., 360.)).unwrap();
            let inside = terrain_drag(view, projection, viewport, origin.y,
                (512., 360.), (642., 360.)).unwrap();
            assert!(across_edge.abs_diff_eq(inside, 0.001), "{across_edge:?} vs {inside:?}");
            let moved_view = Mat4::look_at_rh(origin + eye + movement, origin + movement, Vec3::Y);
            let pixel = (projection * moved_view).project_point3(origin);
            assert!(((pixel.x + 1.) * 640. - end.0).abs() < 0.25);
            assert!(((1. - pixel.y) * 360. - end.1).abs() < 0.25);
            assert!(terrain_drag(moved_view, projection, viewport, origin.y, end, end).is_none());
            assert!(terrain_drag(view, projection, viewport, 2000., start, end).is_none());
        }
    }

    #[test]
    fn modern_zoom_preserves_coalesced_trackpad_distance_and_wheel_direction() {
        use winit::event::MouseScrollDelta::{LineDelta, PixelDelta};
        let pixels = |dy| modern_zoom_steps(&PixelDelta(winit::dpi::PhysicalPosition::new(0., dy)));
        assert_eq!(pixels(40.), modern_zoom_steps(&LineDelta(0., 1.)));
        assert_eq!(pixels(40.), 40. * pixels(1.));
        assert_eq!(pixels(-40.), 1.);
        assert_eq!(pixels(0.), 0.);
    }
}
