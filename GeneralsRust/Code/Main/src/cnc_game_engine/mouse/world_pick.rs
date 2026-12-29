#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;

/// C++ `Bridge::pickBridge` intersects the cursor ray with a bridge deck
/// plane, then accepts the point only inside its four-corner footprint.
/// Frozen endpoints and width describe that same rectangle in Y-up space.
pub(super) fn raycast_frozen_bridge(
    near: Vec3,
    far: Vec3,
    bridges: &[crate::presentation_frame::PresentationBridgeSegment],
) -> Option<Vec3> {
    let ray = far - near;
    if !near.is_finite() || !far.is_finite() {
        return None;
    }
    // The frozen map data is in parse order, while C++ addBridgeToLogic
    // prepends each bridge and pickBridge walks that linked list from head.
    bridges.iter().rev().find_map(|bridge| {
        let start = Vec3::from_array(bridge.start);
        let end = Vec3::from_array(bridge.end);
        let along = Vec2::new(end.x - start.x, end.z - start.z);
        let length_squared = along.length_squared();
        if !start.is_finite()
            || !end.is_finite()
            || !bridge.width.is_finite()
            || bridge.width <= 0.0
            || length_squared <= PICK_RAY_EPSILON
        {
            return None;
        }

        // Deck height varies linearly from the first end to the second.
        // Solve ray.y(t) == deck_height(ray.xz(t)) for the plane hit.
        let rise = end.y - start.y;
        let near_fraction =
            Vec2::new(near.x - start.x, near.z - start.z).dot(along) / length_squared;
        let ray_fraction_rate = Vec2::new(ray.x, ray.z).dot(along) / length_squared;
        let denominator = ray.y - rise * ray_fraction_rate;
        if !denominator.is_finite() || denominator.abs() <= PICK_RAY_EPSILON {
            return None;
        }
        let t = (start.y + rise * near_fraction - near.y) / denominator;
        if !t.is_finite() || !(0.0..=1.0).contains(&t) {
            return None;
        }
        let hit = near + ray * t;
        let relative = Vec2::new(hit.x - start.x, hit.z - start.z);
        let length_fraction = relative.dot(along) / length_squared;
        let cross = relative.x * along.y - relative.y * along.x;
        (hit.is_finite()
            && (0.0..=1.0).contains(&length_fraction)
            && cross.abs() <= bridge.width * 0.5 * length_squared.sqrt())
        .then_some(hit)
    })
}

pub(super) fn higher_bridge_or_terrain(
    terrain: Option<Vec3>,
    bridge: Option<Vec3>,
) -> Option<Vec3> {
    match (terrain, bridge) {
        (Some(ground), Some(deck)) if deck.y > ground.y => Some(deck),
        (Some(ground), _) => Some(ground),
        (None, deck) => deck,
    }
}

/// Input events and GPUI use logical window points. Projection math uses
/// tactical pixels relative to the view. Captured drags must stay unclamped.
fn relative_to_view(screen: (f32, f32), origin: (f32, f32)) -> (f32, f32) {
    (screen.0 - origin.0, screen.1 - origin.1)
}

fn inside_view(point: (f32, f32), size: (f32, f32)) -> bool {
    (0.0..size.0).contains(&point.0) && (0.0..size.1).contains(&point.1)
}

#[test]
fn tactical_pointer_matches_the_same_ground_ray_with_each_hud_dock() {
    let view = Mat4::look_at_rh(Vec3::new(0., 140., 180.), Vec3::ZERO, Vec3::Y);
    let projection = Mat4::perspective_rh(0.8, 1.6, 1., 2000.);
    let size = (960., 600.);
    let local = (531.25, 316.5);
    let expected = unproject_mouse_ray(view, projection, local, size.0, size.1).unwrap();
    for origin in [(0., 0.), (240., 0.), (200., 24.)] {
        let window = (local.0 + origin.0, local.1 + origin.1);
        let point = relative_to_view(window, origin);
        assert!(inside_view(point, size));
        assert_eq!(unproject_mouse_ray(view, projection, point, size.0, size.1), Some(expected));
        assert!(inside_view(relative_to_view(origin, origin), size));
        for outside in [
            (origin.0 - 0.5, origin.1),
            (origin.0 + size.0, origin.1),
            (origin.0, origin.1 + size.1),
        ] {
            assert!(!inside_view(relative_to_view(outside, origin), size));
        }
    }
}

impl CnCGameEngine {
    pub(in crate::cnc_game_engine) fn tactical_pointer(&self, screen: (f32, f32)) -> (f32, f32) {
        relative_to_view(screen, self.tactical_viewport_origin())
    }

    pub(in crate::cnc_game_engine) fn inside_tactical_view(&self, screen: (f32, f32)) -> bool {
        inside_view(self.tactical_pointer(screen), self.tactical_viewport_size())
    }

    pub(in crate::cnc_game_engine) fn update_mouse_world_position(&mut self) {
        // C++ maps device coordinates through the active W3D camera.  The former
        // whole-map linear interpolation only happened to work while the camera
        // was centered and made ordinary selection/orders drift after panning,
        // rotation, or zoom.
        // A script/minimap/hotkey can change the orbit between normal camera
        // ticks and an OS mouse event.  Pick from the pose that will actually
        // be rendered, rather than the previous frame's matrix.
        if self.camera_transform_needs_rebuild() {
            self.apply_camera_orbit_transform();
        }
        if let Some(position) = self.mouse_world_position_at_screen(self.pointer.mouse_position) {
            self.pointer.mouse_world_position = position;
        }
    }

    /// Project a client point through the current camera without moving the
    /// cursor. Original `W3DView::screenToTerrain` prefers a higher bridge deck.
    pub(in crate::cnc_game_engine) fn mouse_world_position_at_screen(
        &self,
        screen: (f32, f32),
    ) -> Option<Vec3> {
        let (view_w, view_h) = self.tactical_viewport_size();
        let screen = self.tactical_pointer(screen);
        #[cfg(gpui_menu_native)]
        if self.native_bar_visible() && !inside_view(screen, (view_w, view_h)) {
            return None;
        }
        if screen.1 > view_h {
            return None;
        }
        let (world_min, world_max) = self.presentation_world_bounds();
        let world_env = self
            .render.render_pipeline
            .presentation_frame()
            .or(self.last_presentation_frame.as_deref())
            .map(|frame| &frame.world_env);
        let (near, far) = unproject_mouse_ray(
            self.displayed_view_matrix(),
            self.game_logic.view.session_view.camera.projection_matrix,
            screen,
            view_w,
            view_h,
        )?;
        let ground = raycast_frozen_terrain(near, far, world_min, world_max, world_env)
            .or_else(|| raycast_ground_plane_clamped(near, far, world_min, world_max, world_env));
        let deck = world_env.and_then(|env| raycast_frozen_bridge(near, far, &env.bridge_segments));
        higher_bridge_or_terrain(ground, deck)
    }

    pub(in crate::cnc_game_engine) fn presentation_selected_unit_hints(
        &self,
        ids: &[crate::game_logic::ObjectId],
    ) -> Vec<crate::command_system::PresentationSelectedUnitHint> {
        self.last_presentation_frame.as_ref().map_or_else(Vec::new, |frame| frame.selected_unit_hints(ids))
    }

    pub(in crate::cnc_game_engine) fn presentation_target_hint(
        &self,
        id: crate::game_logic::ObjectId,
    ) -> Option<crate::command_system::PresentationTargetHint> {
        self.last_presentation_frame.as_ref()?.target_hint(id)
    }

    pub(in crate::cnc_game_engine) fn find_object_at_cursor(
        &self,
        command_context: bool,
    ) -> Option<ObjectId> {
        self.host_pick_object_at_cursor(command_context)
    }

    /// C++ `InGameUI::setPreventLeftClickDeselectionInAlternateMouseModeForOneClick`.
    pub(in crate::cnc_game_engine) fn host_set_prevent_left_click_deselection(
        &mut self,
        enabled: bool,
    ) {
        self.pointer.prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click = enabled;
        #[cfg(feature = "game_client")]
        self.control.game_client
            .in_game_ui_subsystem_mut()
            .expect("receiving InGameUI initialized")
            .set_prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click(enabled);
    }

    /// C++ `SelectionXlat.cpp:935-943`: consume the one-click keep-selection flag.
    pub(in crate::cnc_game_engine) fn host_consume_prevent_left_click_deselection(
        &mut self,
    ) -> bool {
        #[cfg(feature = "game_client")]
        let leftover = self
            .control.game_client
            .in_game_ui_subsystem()
            .expect("receiving InGameUI initialized")
            .get_prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click();
        #[cfg(not(feature = "game_client"))]
        let leftover = false;
        let prevent =
            self.pointer.prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click || leftover;
        if prevent {
            self.host_set_prevent_left_click_deselection(false);
        }
        prevent
    }
}
