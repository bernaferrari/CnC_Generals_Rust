#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;
use crate::cnc_game_engine::selection::extend_local_selection;
use crate::graphics::selection_renderer::MarqueeMode;

/// Ctrl-drag edits the current group without selecting any new units.
/// Preserve the order of survivors, including the original lead unit.
fn subtract_boxed_units(mut current: Vec<ObjectId>, boxed: &[ObjectId]) -> Option<Vec<ObjectId>> {
    let before = current.len();
    let removed: std::collections::HashSet<_> = boxed.iter().copied().collect();
    current.retain(|id| !removed.contains(id));
    (before != current.len()).then_some(current)
}

#[test]
fn modern_ctrl_drag_preserves_order_allows_empty_and_ignores_misses() {
    let [a, b, c, d] = [4, 2, 8, 1].map(ObjectId);
    let group = vec![a, b, c];
    assert_eq!(subtract_boxed_units(group.clone(), &[d]), None);
    assert_eq!(
        subtract_boxed_units(group.clone(), &[b, d]),
        Some(vec![a, c])
    );
    assert_eq!(subtract_boxed_units(group, &[a, c, b]), Some(vec![]));
}

/// Match the live marquee threshold. Releasing a small click uses the
/// actual cursor, while collapsing a visible marquee cancels the gesture.
fn modern_left_release_region(
    down: (f32, f32),
    up: (f32, f32),
    tolerance: f32,
    marquee_was_visible: bool,
) -> Option<(Vec2, Vec2)> {
    let anchor = Vec2::from(down).trunc();
    let cursor = Vec2::from(up).trunc();
    if (cursor - anchor).abs().max_element() <= tolerance {
        let point = Vec2::from(up);
        return (!marquee_was_visible).then_some((point, point));
    }
    Some((anchor.min(cursor), anchor.max(cursor)))
}

#[test]
fn modern_marquee_matches_feedback_and_cannot_turn_back_into_a_click() {
    let anchor = (100.25, 100.5);
    for threshold in [3., 5., 7., 10.] {
        let edge = (anchor.0 + threshold, anchor.1 - 1.);
        let cursor = Vec2::from(edge);
        assert_eq!(
            modern_left_release_region(anchor, edge, threshold, false),
            Some((cursor, cursor))
        );
        assert_eq!(modern_left_release_region(anchor, edge, threshold, true), None);
        assert_eq!(modern_left_release_region(anchor, anchor, threshold, true), None);
        let outside = (edge.0 + 1., edge.1);
        for (down, up) in [(anchor, outside), (outside, anchor)] {
            let (lo, hi) = modern_left_release_region(down, up, threshold, true).unwrap();
            assert_eq!(lo, Vec2::new(100., 99.));
            assert_eq!(hi, Vec2::new(101. + threshold, 100.));
        }
    }
}

/// Only refine the plain ground move selected by CommandXlat. Object
/// interactions, waypoint mode, forced orders and special powers own their
/// own command types and bypass this step.
fn ground_context_order(
    destination: Vec3,
    factory_rally: bool,
    auto_attack: bool,
    queue_move: bool,
) -> crate::command_system::CommandType {
    use crate::command_system::CommandType;
    if factory_rally {
        CommandType::SetRallyPoint {
            location: destination,
        }
    } else if auto_attack {
        CommandType::AttackMoveTo {
            destination,
            max_shots: -1,
        }
    } else if queue_move {
        CommandType::AddWaypoint { destination }
    } else {
        CommandType::MoveTo {
            destination,
            waypoints: Vec::new(),
        }
    }
}

/// Modern pan consumes the screen anchor as soon as a drag starts.
/// A long stationary press still counts as an order, but crossing the drag
/// threshold and returning to the same pixel must never issue one.
#[cfg(test)]
fn right_release_is_click(
    anchor: Option<(f32, f32)>,
    cursor: (f32, f32),
    elapsed_ms: u128,
    camera_delta: f32,
    modern_order: bool,
) -> bool {
    right_release_with_threshold(
        anchor,
        cursor,
        elapsed_ms,
        camera_delta,
        modern_order,
        host_mouse_drag_tolerance_px(),
    )
}

fn right_release_with_threshold(
    anchor: Option<(f32, f32)>,
    cursor: (f32, f32),
    elapsed_ms: u128,
    camera_delta: f32,
    modern_order: bool,
    tolerance: f32,
) -> bool {
    let Some((x, y)) = anchor else { return false };
    let (dx, dy) = (cursor.0 - x, cursor.1 - y);
    if modern_order {
        dx.abs().max(dy.abs()) <= tolerance && camera_delta <= host_mouse_drag_tolerance_3d()
    } else {
        host_rmb_release_is_click(dx, dy, elapsed_ms, camera_delta)
    }
}

#[test]
fn modern_order_click_survives_holding_but_never_a_pan() {
    let point = (150., 260.);
    let held = host_mouse_drag_tolerance_ms() + 1;
    assert!(right_release_is_click(Some(point), point, held, 0., true));
    assert!(!right_release_is_click(Some(point), point, held, 0., false));
    assert!(!right_release_is_click(None, point, 1, 0., true));
    assert!(!right_release_is_click(
        Some(point),
        (point.0 + host_mouse_drag_tolerance_px() + 1., point.1),
        1,
        0.,
        true,
    ));
    assert!(!right_release_is_click(
        Some(point),
        point,
        1,
        host_mouse_drag_tolerance_3d() + 1.,
        true,
    ));
}

#[test]
fn modern_ground_waypoints_preserve_factory_rally_and_active_orders() {
    use crate::command_system::CommandType;
    let p = Vec3::new(123., 45., 678.);
    assert_eq!(
        ground_context_order(p, false, false, true),
        CommandType::AddWaypoint { destination: p }
    );
    assert_eq!(
        ground_context_order(p, false, false, false),
        CommandType::MoveTo {
            destination: p,
            waypoints: Vec::new()
        }
    );
    for queue_move in [false, true] {
        assert_eq!(
            ground_context_order(p, true, false, queue_move),
            CommandType::SetRallyPoint { location: p }
        );
        assert_eq!(
            ground_context_order(p, false, true, queue_move),
            CommandType::AttackMoveTo {
                destination: p,
                max_shots: -1
            }
        );
    }
}

/// InGameUI.cpp points local +X along the terrain drag. In the Y-up
/// renderer a positive hull yaw turns +X toward -Z.
fn placement_drag_yaw(dx: f32, dz: f32) -> f32 {
    game_engine::common::system::geometry::coord2d_to_angle(dx, -dz)
}

#[test]
fn placement_drag_points_the_hull_along_the_ground_drag() {
    for drag in [Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z, Vec3::new(-3., 0., 4.)] {
        let yaw = placement_drag_yaw(drag.x, drag.z);
        let front = glam::Mat4::from_rotation_y(yaw).transform_vector3(Vec3::X);
        assert!(front.abs_diff_eq(drag.normalize(), 1e-5));
    }
}

impl CnCGameEngine {
    /// C++ `GameWinBlockInput` `GWM_LEFT_UP` (`GameWindow.cpp:1480-1491`):
    /// release over the control bar cancels the marquee without applying
    /// the area selection.
    pub(in crate::cnc_game_engine) fn cancel_area_select_from_control_bar(&mut self) {
        if self
            .orders.pending_structure_placement
            .as_ref()
            .is_some_and(|p| p.anchor.is_some())
        {
            self.clear_structure_placement_anchor();
        }
        self.selection.is_dragging = false;
        self.orders.planned_orders.editing = false;
        self.pointer.last_click_time = None;
        self.pointer.last_click_position = None;
        self.selection.selection_start = None;
        self.selection.selection_start_screen = None;
        self.pointer.left_click_release_behavior = LeftMouseReleaseBehavior::Selection;
        #[cfg(feature = "game_client")]
        {
            self.control.game_client
                .in_game_ui_subsystem_mut()
                .expect("receiving InGameUI initialized")
                .set_selecting(false);
        }
    }

    /// C++ `LookAtXlat` `MSG_META_OPTIONS` `stopScrolling` + `SelectionXlat`
    /// `m_leftMouseButtonIsDown = FALSE`.
    pub(in crate::cnc_game_engine) fn apply_meta_options_interrupt(&mut self) {
        let _ = super::selection_hud::meta_options_clears_lookat_and_drag();
        self.stop_rmb_lookat_scroll();
        self.cancel_area_select_from_control_bar();
    }

    pub(in crate::cnc_game_engine) fn host_quit_menu_blocks_world_selection(&self) -> bool {
        if self.pause.quit_menu_host_active {
            return true;
        }
        #[cfg(feature = "game_client")]
        {
            return self
                .control.game_client
                .in_game_ui_subsystem()
                .expect("receiving InGameUI initialized")
                .is_quit_menu_visible()
                || self.control.game_client.quit_menu_visible();
        }
        #[cfg(not(feature = "game_client"))]
        {
            false
        }
    }

    /// C++ `SelectionXlat.cpp:953-961` RMB-down click-vs-scroll samples.
    pub(in crate::cnc_game_engine) fn note_rmb_deselect_anchor(&mut self) {
        self.pointer.rmb_deselect_down_at = Some(self.pointer.host_input_at.unwrap_or_else(Instant::now));
        self.pointer.rmb_deselect_down_screen = Some(self.pointer.mouse_position);
        self.pointer.rmb_deselect_down_camera = Some(self.game_logic.view.session_view.camera.camera_position);
    }

    /// C++ `SelectionXlat.cpp:982-1000`: pixel + time + camera 3D gates.
    pub(in crate::cnc_game_engine) fn rmb_release_is_deselect_click(&self) -> bool {
        let elapsed_ms = self
            .pointer.rmb_deselect_down_at
            .map(|started| self.pointer.host_input_at.unwrap_or_else(Instant::now).saturating_duration_since(started).as_millis())
            .unwrap_or(u128::MAX);
        let camera_delta = self
            .pointer.rmb_deselect_down_camera
            .map(|down| (self.game_logic.view.session_view.camera.camera_position - down).length())
            .unwrap_or(f32::MAX);
        right_release_with_threshold(
            self.pointer.rmb_deselect_down_screen,
            self.pointer.mouse_position,
            elapsed_ms,
            camera_delta,
            self.modern_camera_enabled() && self.pointer.use_alternate_mouse,
            self.drag_threshold(),
        )
    }

    pub(in crate::cnc_game_engine) fn marquee_mode(&self) -> MarqueeMode {
        if !self.modern_camera_enabled() {
            MarqueeMode::Classic
        } else if self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Shift)) {
            MarqueeMode::Add
        } else if self.pointer.use_alternate_mouse
            && self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Control))
            && !self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Alt))
        {
            MarqueeMode::Remove
        } else {
            MarqueeMode::Replace
        }
    }

    pub(in crate::cnc_game_engine) fn host_is_selecting(&self) -> bool {
        self.selection.is_dragging
            && !self.orders.planned_orders.editing
            && self.orders.pending_structure_placement.is_none()
            && matches!(
                self.pointer.left_click_release_behavior,
                LeftMouseReleaseBehavior::SelectionDragHint
                    | LeftMouseReleaseBehavior::ContextCommandDragHint
            )
    }

    pub(in crate::cnc_game_engine) fn update_area_selection_from_cursor(&mut self) {
        if self.selection.is_dragging
            && self.orders.pending_structure_placement.is_none()
            && let Some(anchor) = self.selection.selection_start_screen
        {
            self.pointer.left_click_release_behavior = track_area_with_threshold(
                self.pointer.left_click_release_behavior,
                anchor,
                self.pointer.mouse_position,
                if self.modern_camera_enabled() {
                    self.drag_threshold()
                } else {
                    host_mouse_drag_tolerance_px()
                },
            );
        }
        self.sync_host_selecting_flag();
    }

    pub(in crate::cnc_game_engine) fn sync_host_selecting_flag(&mut self) {
        #[cfg(feature = "game_client")]
        {
            let selecting = self.host_is_selecting();
            self.control.game_client
                .in_game_ui_subsystem_mut()
                .expect("receiving InGameUI initialized")
                .set_selecting(selecting);
        }
    }

    pub(in crate::cnc_game_engine) fn apply_structure_placement_angle(&mut self, angle: f32) {
        if let Some(pending) = self.orders.pending_structure_placement.as_mut() {
            pending.facing = angle;
        }
        self.game_hud_mut()
            .construction_panel
            .set_structure_placement_facing(angle);
        #[cfg(feature = "game_client")]
        if let Some(ui) = self.control.game_client.in_game_ui_subsystem_mut() {
            ui.set_placement_angle(angle);
        }
    }

    /// C++ `W3DView::screenToTerrain` analog through the live WGPU camera.
    /// Placement drag/confirm reprojects the original screen pixel so a camera
    /// pan during rotate does not spin the ghost around a stale world point.
    fn screen_to_terrain(&self, screen: (f32, f32)) -> Option<Vec3> {
        let (view_w, view_h) = self.tactical_viewport_size();
        let (world_min, world_max) = self.presentation_world_bounds();
        let world_env = self
            .render.render_pipeline
            .presentation_frame()
            .or(self.last_presentation_frame.as_deref())
            .map(|frame| &frame.world_env);
        unproject_mouse_ray(
            self.displayed_view_matrix(),
            self.game_logic.view.session_view.camera.projection_matrix,
            self.tactical_pointer(screen),
            view_w,
            view_h,
        )
        .and_then(|(near, far)| {
            raycast_frozen_terrain(near, far, world_min, world_max, world_env).or_else(|| {
                raycast_ground_plane_clamped(near, far, world_min, world_max, world_env)
            })
        })
    }

    /// C++ `PlaceEventTranslator.cpp:68-75` — `findObjectByID` of the pending
    /// place source. Dead/sold/missing builder cancels instead of anchoring.
    fn pending_place_builder_is_gone(&self) -> bool {
        let Some(id) = self
            .orders.pending_structure_placement
            .as_ref()
            .and_then(|pending| pending.source)
        else {
            return true;
        };
        let Some(object) = self.presentation_ro(id) else {
            return !self.presentation_or_boot_object_alive(id);
        };
        object.destroyed || object.health_current <= 0.0 || object.construction.sold
    }

    pub(in crate::cnc_game_engine) fn build_grid_mode(&self) -> i32 {
        #[cfg(gpui_menu_native)]
        if self.control.control_bar.native_hud() {
            return self.modern_setting("ModernBuildGrid", 0);
        }
        0
    }

    pub(in crate::cnc_game_engine) fn align_build_point(&self, point: Vec3) -> Vec3 {
        if self.build_grid_mode() != 2 {
            return point;
        }
        let sites = self
            .orders.pending_structure_placement
            .as_ref()
            .map_or([None; 2], |p| p.grid_sites);
        let mut snapped = Self::aligned_grid_point(point, sites);
        snapped.y = self.sample_presentation_height_under(snapped);
        snapped
    }

    pub(in crate::cnc_game_engine) const BUILD_GRID_STEP: f32 = 2. * PATHFIND_CELL_SIZE_F;

    pub(in crate::cnc_game_engine) fn nearest_grid_point(point: Vec3) -> Vec3 {
        // Diagonal tile axes. Integer half-steps put every snapped center
        // exactly on the simulation lattice, without accumulating yaw error.
        let u = ((point.x + point.z) / Self::BUILD_GRID_STEP).round();
        let v = ((point.x - point.z) / Self::BUILD_GRID_STEP).round();
        let half = Self::BUILD_GRID_STEP * 0.5;
        Vec3::new((u + v) * half, point.y, (u - v) * half)
    }

    // Express both mouse drift and spacing in diamond cells, independent
    // of camera orientation, terrain elevation, zoom and display scale.
    fn grid_delta(a: Vec3, b: Vec3) -> glam::Vec2 {
        let d = a - b;
        glam::Vec2::new(d.x + d.z, d.x - d.z) / Self::BUILD_GRID_STEP
    }

    fn aligned_grid_point(point: Vec3, sites: [Option<Vec3>; 2]) -> Vec3 {
        let Some(last) = sites[0] else {
            return Self::nearest_grid_point(point);
        };
        let mut cells = Self::grid_delta(point, last);
        if let Some(previous) = sites[1] {
            let interval = Self::grid_delta(last, previous);
            if interval.length_squared() >= 9.0 && cells.distance_squared(interval) <= 1.25 * 1.25 {
                cells = interval;
            }
        }
        // Catch a small perpendicular miss without pulling the cursor back
        // when the player starts a fresh row.
        if cells.x.abs() >= 3.0 && cells.y.abs() < 0.90 {
            cells.y = 0.0;
        } else if cells.y.abs() >= 3.0 && cells.x.abs() < 0.90 {
            cells.x = 0.0;
        }
        let half = Self::BUILD_GRID_STEP * 0.5;
        let c = cells.round();
        Vec3::new(
            last.x + (c.x + c.y) * half,
            point.y,
            last.z + (c.x - c.y) * half,
        )
    }

    /// Signed length in cells. Positive selects the first diamond axis,
    /// negative the second. A zero value means there is no shared row.
    pub(in crate::cnc_game_engine) fn grid_row_length(center: Vec3, last: Option<Vec3>) -> f32 {
        let Some(last) = last else { return 0.0 };
        let d = Self::grid_delta(center, last).abs();
        if d.x >= 3.0 && d.y == 0.0 {
            d.x
        } else if d.y >= 3.0 && d.x == 0.0 {
            -d.y
        } else {
            0.0
        }
    }

    fn build_drag_yaw(&self, dx: f32, dz: f32) -> f32 {
        let yaw = placement_drag_yaw(dx, dz);
        if self.build_grid_mode() == 2 {
            let step = std::f32::consts::FRAC_PI_4;
            (yaw / step).round() * step
        } else {
            yaw
        }
    }

    /// InGameUI.cpp:1395 uses the press point for both the ghost and its
    /// footprint. In modern mode keep that ground point even if the view pans.
    pub(in crate::cnc_game_engine) fn placement_origin(
        &self,
        anchor: Option<StructurePlacementAnchor>,
    ) -> Vec3 {
        let origin = placement_ground_point(
            anchor,
            self.pointer.mouse_world_position,
            self.modern_camera_enabled(),
            |screen| self.screen_to_terrain(screen),
        );
        self.align_build_point(origin)
    }

    /// C++ PlaceEventTranslator RAW_MOUSE_POSITION: `setPlacementEnd` after 5px.
    pub(in crate::cnc_game_engine) fn update_anchored_placement_from_cursor(&mut self) {
        let Some(anchor) = self
            .orders.pending_structure_placement
            .as_ref()
            .and_then(|pending| pending.anchor)
        else {
            return;
        };
        if !self.selection.is_dragging
            || self
                .orders.pending_structure_placement
                .as_ref()
                .is_some_and(|p| p.row_drag)
        {
            return;
        }
        let dx = self.pointer.mouse_position.0 - anchor.screen.0;
        let dy = self.pointer.mouse_position.1 - anchor.screen.1;
        if !placement_screen_drag_exceeds_threshold(dx, dy) {
            return;
        }
        self.mirror_structure_placement_end();
        // Measure rotation from the raw press. The offset to the nearest
        // grid intersection must never contribute to the drag direction.
        let start_world = if self.build_grid_mode() == 2 {
            anchor.world
        } else {
            self.placement_origin(Some(anchor))
        };
        let end_world = self.pointer.mouse_world_position;
        let wdx = end_world.x - start_world.x;
        let wdz = end_world.z - start_world.z;
        if wdx.abs() <= f32::EPSILON && wdz.abs() <= f32::EPSILON {
            return;
        }
        self.apply_structure_placement_angle(self.build_drag_yaw(wdx, wdz));
    }

    fn mirror_structure_placement_end(&mut self) {
        #[cfg(feature = "game_client")]
        if let Some(ui) = self.control.game_client.in_game_ui_subsystem_mut() {
            ui.set_placement_end(Some(
                game_client::message_stream::game_message::ICoord2D::new(
                    self.pointer.mouse_position.0 as i32,
                    self.pointer.mouse_position.1 as i32,
                ),
            ));
        }
    }

    pub(in crate::cnc_game_engine) fn handle_left_click(&mut self) {
        if !self.lookat_input_enabled() {
            return;
        }
        self.selection.is_dragging = true;
        self.selection.selection_start = Some(self.pointer.mouse_world_position);
        self.selection.selection_start_screen = Some(self.pointer.mouse_position);
        self.pointer.left_click_release_behavior = LeftMouseReleaseBehavior::Selection;
        let mouse_pos = self.pointer.mouse_world_position;
        self.orders.planned_orders.editing = self.planning_gesture_enabled();
        if self.orders.planned_orders.editing {
            return;
        }

        // C++ GameClient.cpp:276-280 attach order (lower number first):
        // PlaceEventTranslator 30, GUICommandTranslator 40, SelectionTranslator
        // 50, CommandTranslator 70.  Both Place and GUI own LMB in every
        // mouse layout and must outrank a stale double-click selection.
        if self.orders.pending_structure_placement.is_some() {
            let row_drag = self.modern_shift_order() && self.row_gesture_available();
            if self.pending_place_builder_is_gone() {
                self.cancel_structure_placement_from_ui();
            } else if let Some(pending) = self.orders.pending_structure_placement.as_mut() {
                pending.row_drag = row_drag;
                pending.anchor = Some(StructurePlacementAnchor {
                    screen: self.pointer.mouse_position,
                    world: mouse_pos,
                });
                #[cfg(feature = "game_client")]
                if let Some(ui) = self.control.game_client.in_game_ui_subsystem_mut() {
                    ui.set_placement_start(Some(
                        game_client::message_stream::game_message::ICoord2D::new(
                            self.pointer.mouse_position.0 as i32,
                            self.pointer.mouse_position.1 as i32,
                        ),
                    ));
                }
                return;
            }
        }
        if self.orders.pending_map_command.is_some() {
            // C++ CommandXlat issueMoveToLocationCommand / evaluateContextCommand:
            // waypoint mode (Alt or sticky) outranks any armed GUI command.
            let waypoint =
                self.orders.sticky_waypoint_mode || self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Alt));
            if waypoint {
                let selected = self.ui_selected_ids(self.current_player_id);
                if !selected.is_empty() {
                    self.host_admit_user_command(crate::command_system::GameCommand {
                        command_type: crate::command_system::CommandType::AddWaypoint {
                            destination: mouse_pos,
                        },
                        player_id: self.current_player_id,
                        command_id: 0,
                        timestamp: crate::platform::wall_time_now(),
                        selected_units: selected,
                        modifier_keys: crate::command_system::ModifierKeys {
                            ctrl: false,
                            shift: false,
                            alt: true,
                        },
                    });
                }
                self.pointer.left_click_release_behavior = LeftMouseReleaseBehavior::Suppress;
                return;
            }
            let target = self.find_object_at_cursor(false);
            self.commit_pending_map_command(mouse_pos, target);
            self.pointer.left_click_release_behavior = LeftMouseReleaseBehavior::Suppress;
            return;
        }

        // C++ Mouse.cpp:209-214 — OS double-click (GetDoubleClickTime + SM_CXDOUBLECLK).
        let now = self.pointer.host_input_at.unwrap_or_else(Instant::now);
        let is_double_click = if let (Some(last_time), Some(last_screen)) =
            (self.pointer.last_click_time, self.pointer.last_click_position)
        {
            let time_delta = now.duration_since(last_time).as_millis();
            let dx = self.pointer.mouse_position.0 - last_screen.0;
            let dy = self.pointer.mouse_position.1 - last_screen.1;
            is_os_style_double_click(
                time_delta,
                dx,
                dy,
                os_double_click_time_ms(),
                OS_DOUBLE_CLICK_SLOP_PX,
            )
        } else {
            false
        };

        self.pointer.last_click_time = Some(now);
        self.pointer.last_click_position = Some(self.pointer.mouse_position);

        let ctrl_down = self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Control));
        let alt_down = self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Alt));

        if is_double_click && !ctrl_down {
            // C++ SelectionXlat.cpp:453-521 DESTROYs LEFT_DOUBLE_CLICK only when
            // the pick is mass-selectable and locally controlled. Otherwise
            // KEEP_MESSAGE so CommandXlat.cpp:3698-3713 can issue DoGuardPosition
            // (enemy, building, or terrain) when UseDoubleClickAttackMove is on.
            let picked = self.host_pick_selection_at_screen(self.pointer.mouse_position);
            if let Some(object_id) = picked {
                if self.presentation_double_click_consumes(object_id) {
                    self.select_similar_units_for_double_click(object_id, alt_down);
                    self.pointer.left_click_release_behavior = LeftMouseReleaseBehavior::Suppress;
                    return;
                }
            }
            if self.host_try_double_click_guard_command(false) {
                self.pointer.left_click_release_behavior = LeftMouseReleaseBehavior::Suppress;
                return;
            }
        }

        let had_selection = !self.ui_selected_ids(self.current_player_id).is_empty();
        if !self.pointer.use_alternate_mouse && ctrl_down && had_selection {
            // Classic layout: CommandXlat consumes Ctrl+LMB as force attack.
            // Alternate layout leaves force attack on its RMB context route.
            let target = self.find_object_at_cursor(false);
            self.issue_force_attack_from_left_click(mouse_pos, target);
            self.pointer.left_click_release_behavior = LeftMouseReleaseBehavior::Suppress;
            return;
        }

        if !self.pointer.use_alternate_mouse && had_selection {
            // In C++'s classic layout, LMB first gives CommandXlat an
            // opportunity to issue a context command.  Defer until release so
            // a box drag remains SelectionXlat-owned and SelectionInfo tests
            // the released region for a locally selectable Shift target.
            self.pointer.left_click_release_behavior = LeftMouseReleaseBehavior::ContextCommand;
            return;
        }

        // C++ SelectionXlat.cpp:890-898: RAW LMB down only sets the
        // select-feedback anchor. Point selection commits on
        // MSG_MOUSE_LEFT_CLICK (non-drag release at the up pixel).
    }

    /// Apply the selection half of C++ `SelectionXlat` for a point click that
    /// was not consumed by a command/placement path.
    fn select_left_click_target(&mut self, object_id: ObjectId, shift_down: bool) {
        if shift_down {
            if self.is_locally_selectable_click_target(object_id) {
                self.toggle_select_object(object_id);
                return;
            }
            // Shift edits the group. Use a plain click to inspect another player.
            if self.modern_camera_enabled() {
                return;
            }
        }

        if !self.is_point_selectable_click_target(object_id) {
            return;
        }
        // C++ SelectionXlat.cpp:734-739 always posts MSG_CREATE_SELECTED_GROUP.
        // host_set_selection skips another admitted selection when residuals
        // already match, so re-click must still pickAndPlay VoiceSelect.
        let replay_voice = self.selection.selected_objects.as_slice() == [object_id]
            && self.local.selected_ids.as_deref() == Some(&[object_id][..]);
        // Selection residual via host_set_selection.
        self.host_set_selection(self.current_player_id, vec![object_id]);
        if replay_voice {
            self.host_game_logic_mut()
                .queue_create_selected_group_voice(&[object_id]);
        }
        // C++ SelectionXlat.cpp:704-705: successful LMB select resets last group.
        self.selection.last_control_group_select = None;
        self.play_sound_effect(SoundType::Select);
    }

    /// Whether the frozen object is a locally owned target that SelectionXlat
    /// may select. This mirrors the point-selection predicate used both for a
    /// normal LMB selection and for classic Shift+LMB's prefer-selection
    /// override.
    fn is_locally_selectable_click_target(&self, object_id: ObjectId) -> bool {
        // Belt-and-suspenders local selectable check (pick peels FOW first).
        self.last_presentation_frame.as_ref().is_some_and(|frame| {
            frame.objects.iter().any(|o| {
                o.id == object_id
                    && frame.is_owned_by_local(o)
                    && crate::unit_control::UnitControlSystem::presentation_is_selectable(o)
            })
        })
    }

    /// C++ `CanSelectDrawable` + lone enemy/civilian/allied point select
    /// (`SelectionXlat.cpp:181-189`, `679-693`). Drag-select stays local-only.
    fn is_point_selectable_click_target(&self, object_id: ObjectId) -> bool {
        self.last_presentation_frame.as_ref().is_some_and(|frame| {
            frame.objects.iter().any(|o| {
                o.id == object_id
                    && crate::unit_control::UnitControlSystem::presentation_is_selectable(o)
                    && !frame.box_pick_hides_non_local(o)
            })
        })
    }

    /// Shift+click residual: add friendly unit or remove if already selected.
    pub(in crate::cnc_game_engine) fn toggle_select_object(&mut self, object_id: ObjectId) {
        // Presentation-only: InGame always has last_presentation_frame.
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let is_friendly_selectable = frame
            .objects
            .by_id(object_id)
            .map(|o| {
                frame.is_owned_by_local(o)
                    && !o.destroyed
                    && crate::unit_control::UnitControlSystem::presentation_is_selectable(o)
            })
            .unwrap_or(false);
        if !is_friendly_selectable {
            return;
        }

        let mut selection = self.ui_selected_ids(self.current_player_id);
        if selection.contains(&object_id) {
            selection.retain(|&id| id != object_id);
            // C++ MSG_REMOVE_FROM_SELECTED_GROUP — no pickAndPlay.
            self.host_set_selection_no_sound(self.current_player_id, selection);
        } else {
            let Some(selection) = extend_local_selection(frame, selection, vec![object_id]) else {
                return;
            };
            // C++ MSG_CREATE_SELECTED_GROUP (addToGroup) — VoiceSelect.
            self.host_set_selection(self.current_player_id, selection);
        }
        // C++ SelectionXlat.cpp:704-705 after DESTROY_MESSAGE LMB select.
        self.selection.last_control_group_select = None;
        self.play_sound_effect(SoundType::Select);
    }

    /// Ctrl+LMB ForceAttack (object or ground).
    /// Via `host_issue_force_attack_from_left_click`.
    pub(in crate::cnc_game_engine) fn issue_force_attack_from_left_click(
        &mut self,
        location: Vec3,
        target_object: Option<ObjectId>,
    ) {
        // Thin wrapper — residual via host helper.
        self.host_issue_force_attack_from_left_click(location, target_object)
    }

    /// Ctrl+LMB ForceAttack (object or ground).
    pub(in crate::cnc_game_engine) fn host_issue_force_attack_from_left_click(
        &mut self,
        location: Vec3,
        target_object: Option<ObjectId>,
    ) {
        // Host residual helper.
        // Selection prefers engine/presentation freeze.
        let mut selected = self.ui_selected_ids(self.current_player_id);
        if selected.is_empty() {
            return;
        }

        if !self.host_selection_can_force_attack(location, target_object) {
            return;
        }

        let command_type = if let Some(tid) = target_object {
            crate::command_system::CommandType::ForceAttackObject { target_id: tid }
        } else {
            crate::command_system::CommandType::ForceAttackGround { location }
        };
        self.host_admit_user_command(crate::command_system::GameCommand {
            command_type,
            player_id: self.current_player_id,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            selected_units: selected,
            modifier_keys: crate::command_system::ModifierKeys {
                ctrl: true,
                shift: false,
                alt: false,
            },
        });
    }

    fn host_note_right_double_click(&mut self) -> bool {
        // C++ Mouse.cpp promotes right MBS_DoubleClick from the OS, so the
        // gate is the OS double-click time plus the SM_CXDOUBLECLK screen
        // slop — not a 10-world-unit pad (matches the LMB residual path).
        let now = self.pointer.host_input_at.unwrap_or_else(Instant::now);
        let is_double = if let (Some(last_time), Some(last_screen)) =
            (self.pointer.last_right_click_time, self.pointer.last_right_click_screen)
        {
            let time_delta = now.duration_since(last_time).as_millis();
            let dx = self.pointer.mouse_position.0 - last_screen.0;
            let dy = self.pointer.mouse_position.1 - last_screen.1;
            is_os_style_double_click(
                time_delta,
                dx,
                dy,
                os_double_click_time_ms(),
                OS_DOUBLE_CLICK_SLOP_PX,
            )
        } else {
            false
        };
        self.pointer.last_right_click_time = Some(now);
        self.pointer.last_right_click_screen = Some(self.pointer.mouse_position);
        is_double
    }

    /// C++ `CommandXlat.cpp:1423-1427` — a locally controlled `KINDOF_MINE`
    /// under the cursor is nulled out before context evaluation, so the click
    /// degrades to a plain position order (move) instead of an object order
    /// or a silent no-op. Ally/neutral/enemy mines are left intact.
    fn peel_locally_controlled_mine_target(&self, target: Option<ObjectId>) -> Option<ObjectId> {
        let id = target?;
        let is_local_mine = self
            .presentation_target_hint(id)
            .is_some_and(|hint| hint.is_mine)
            && self.last_presentation_frame.as_ref().is_some_and(|frame| {
                frame
                    .objects
                    .iter()
                    .any(|o| o.id == id && frame.is_owned_by_local(o))
            });
        if is_local_mine { None } else { Some(id) }
    }

    /// C++ CommandXlat.cpp:3635-3713 double-click attack-move → MSG_DO_GUARD_POSITION.
    fn host_try_double_click_guard_command(&mut self, right_click: bool) -> bool {
        let double_click_attack_move =
            game_engine::common::global_data::read().controls.double_click_attack_move;
        if !double_click_attack_move {
            return false;
        }
        let should_issue_guard = if right_click {
            self.pointer.use_alternate_mouse
        } else {
            !self.pointer.use_alternate_mouse
        };
        if !should_issue_guard {
            return false;
        }

        let selected = self.ui_selected_ids(self.current_player_id);
        if !selected.is_empty() {
            self.host_admit_user_command(crate::command_system::GameCommand {
                command_type: crate::command_system::CommandType::Guard {
                    target: crate::command_system::GuardTarget::Position(self.pointer.mouse_world_position),
                    mode: crate::game_logic::GuardMode::Normal,
                },
                player_id: self.current_player_id,
                command_id: 0,
                timestamp: crate::platform::wall_time_now(),
                selected_units: selected,
                modifier_keys: crate::command_system::ModifierKeys {
                    ctrl: false,
                    shift: false,
                    alt: false,
                },
            });
        }
        #[cfg(feature = "game_client")]
        self.control.game_client
            .in_game_ui_subsystem_mut()
            .expect("receiving InGameUI initialized")
            .trigger_double_click_attack_move_guard_hint((
                self.pointer.mouse_world_position.x,
                self.pointer.mouse_world_position.z,
                self.pointer.mouse_world_position.y,
            ));
        true
    }

    /// C++ `canAnyForceAttack` / `canObjectForceAttack` (CommandXlat.cpp:152-267).
    fn host_selection_can_force_attack(
        &self,
        location: Vec3,
        target_object: Option<ObjectId>,
    ) -> bool {
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return false;
        };
        let selected = self.ui_selected_ids(self.current_player_id);
        for id in selected {
            let Some(attacker) = frame.objects.iter().find(|o| o.id == id) else {
                continue;
            };
            if presentation_object_can_force_attack(frame, attacker, target_object, location) {
                return true;
            }
        }
        false
    }

    pub(in crate::cnc_game_engine) fn select_similar_units(&mut self, clicked_object_id: ObjectId) {
        // C++ `InGameUI::selectUnitsMatchingCurrentSelection` (`InGameUI.cpp:4900-4916`):
        // screen first, then map. `selectMatchingAcrossRegion` (`:4671-4750`) unions
        // every locally-controlled selected template (`isEquivalentTo` + carbomb)
        // and ADDS (`MSG_CREATE_SELECTED_GROUP_NO_SOUND` createNewGroup=false).
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let player_team = frame.local_team();
        let current = self.ui_selected_ids(self.current_player_id);
        let mut seeds: Vec<ObjectId> = current
            .iter()
            .copied()
            .filter(|&id| {
                frame
                    .objects
                    .iter()
                    .any(|object| object.id == id && frame.is_owned_by_local(object))
            })
            .collect();
        if seeds.is_empty() {
            if frame
                .objects
                .iter()
                .any(|object| object.id == clicked_object_id && frame.is_owned_by_local(object))
            {
                seeds.push(clicked_object_id);
            } else {
                return;
            }
        }

        let (vw, vh) = self.tactical_viewport_size();
        let viewport = glam::Vec2::new(vw, vh);
        let mut screen = Vec::new();
        for seed in &seeds {
            screen = union_object_ids(
                screen,
                frame.similar_unit_ids_across_screen(
                    *seed,
                    player_team,
                    self.displayed_view_matrix(),
                    self.game_logic.view.session_view.camera.projection_matrix,
                    viewport,
                ),
            );
        }
        let screen_added = screen.iter().any(|id| !current.contains(id));
        let matching = if screen_added {
            screen
        } else {
            let mut map_wide = Vec::new();
            for seed in &seeds {
                map_wide = union_object_ids(map_wide, frame.similar_unit_ids(*seed, player_team));
            }
            map_wide
        };

        let added = matching.iter().any(|id| !current.contains(id));
        if !added {
            return;
        }
        let selection = union_object_ids(current, matching);
        self.host_set_selection(self.current_player_id, selection);
        self.play_sound_effect(SoundType::Select);
    }

    /// C++ `MSG_MOUSE_LEFT_DOUBLE_CLICK` (`SelectionXlat.cpp:466,486-517`).
    /// Structures are not mass-selectable; ALT selects the same template map-wide.
    /// Shift snapshots the current group and re-adds it (`createNewGroup=false`).
    pub(in crate::cnc_game_engine) fn select_similar_units_for_double_click(
        &mut self,
        clicked_object_id: ObjectId,
        across_map: bool,
    ) {
        let shift_down = self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Shift));
        let previous = if shift_down {
            self.ui_selected_ids(self.current_player_id)
        } else {
            Vec::new()
        };
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        let player_team = frame.local_team();
        let (vw, vh) = self.tactical_viewport_size();
        let scope = self.modern_setting("ModernDoubleClick", 0);
        let across_map = across_map || scope == 2;
        let nearby = !across_map && scope == 1;
        let similar_units = if nearby {
            frame.similar_unit_ids_nearby(clicked_object_id, player_team)
        } else {
            frame.similar_unit_ids_for_double_click(
                clicked_object_id,
                player_team,
                across_map,
                self.displayed_view_matrix(),
                self.game_logic.view.session_view.camera.projection_matrix,
                glam::Vec2::new(vw, vh),
            )
        };
        let template_label = frame
            .objects
            .iter()
            .find(|o| o.id == clicked_object_id)
            .map(|o| o.template_name.clone())
            .unwrap_or_default();

        if similar_units.is_empty() {
            // C++ InGameUI::selectMatchingAcrossScreen/Map: empty seed → GUI:NothingSelected.
            self.host_push_localized_info_message("GUI:NothingSelected");
            return;
        }
        let selection = if shift_down {
            let Some(selection) = extend_local_selection(frame, previous, similar_units) else {
                return;
            };
            selection
        } else {
            similar_units
        };
        // C++ selectSingleDrawableWithoutSound + MSG_CREATE_SELECTED_GROUP_NO_SOUND.
        self.host_set_selection_no_sound(self.current_player_id, selection);
        self.selection.last_control_group_select = None;
        if nearby {
            self.host_push_info_message("Selected matching units nearby");
        } else {
            self.host_push_localized_info_message(if across_map {
                "GUI:SelectedAcrossMap"
            } else {
                "GUI:SelectedAcrossScreen"
            });
        }
        info!(
            "Selected {} similar units ({})",
            self.selection.selected_objects.len(),
            template_label
        );
    }

    /// C++ `isMassSelectable` + `isLocallyControlled` (`SelectionXlat.cpp:475-484`).
    fn presentation_double_click_consumes(&self, object_id: ObjectId) -> bool {
        self.last_presentation_frame.as_ref().is_some_and(|frame| {
            frame.objects.iter().any(|o| {
                o.id == object_id
                    && frame.is_owned_by_local(o)
                    && crate::presentation_frame::PresentationFrame::presentation_is_mass_selectable(
                        o,
                    )
            })
        })
    }

    pub(in crate::cnc_game_engine) fn handle_left_release(
        &mut self,
        origin: MouseInputOrigin,
        physical_lmb_gesture: bool,
    ) {
        if !self.lookat_input_enabled() {
            self.selection.is_dragging = false;
            self.selection.selection_start = None;
            self.selection.selection_start_screen = None;
            self.pointer.left_click_release_behavior = LeftMouseReleaseBehavior::Selection;
            self.sync_host_selecting_flag();
            return;
        }
        let marquee_was_visible = self.host_is_selecting();
        self.selection.is_dragging = false;
        self.sync_host_selecting_flag();
        // SelectionXlat.cpp:918 emits AREA_SELECTION to end the hint.
        // MetaEvent.cpp:563-610 independently derives the release click/region.
        let release_behavior = match std::mem::take(&mut self.pointer.left_click_release_behavior) {
            LeftMouseReleaseBehavior::SelectionDragHint => LeftMouseReleaseBehavior::Selection,
            LeftMouseReleaseBehavior::ContextCommandDragHint => {
                LeftMouseReleaseBehavior::ContextCommand
            }
            release => release,
        };
        let selection_start_screen = self.selection.selection_start_screen.take();

        let Some(start) = self.selection.selection_start.take() else {
            return;
        };

        let end = self.pointer.mouse_world_position;
        if std::mem::take(&mut self.orders.planned_orders.editing) {
            if let Some(anchor) = selection_start_screen {
                self.finish_planning_gesture(anchor);
            }
            return;
        }

        // A map-target, structure placement, force attack, or double-click
        // selection already consumed the press edge.  C++'s higher-priority
        // translators suppress the corresponding release so it cannot also
        // clear selection or issue a second world action.
        if release_behavior == LeftMouseReleaseBehavior::Suppress {
            return;
        }

        if let Some(pending) = self.orders.pending_structure_placement.as_ref() {
            // C++ PlaceEventTranslator requires the press to have armed this placement.
            let Some(anchor) = pending.anchor else {
                return;
            };
            let template = pending.template.clone();
            let (drag_dx, drag_dy) = (
                self.pointer.mouse_position.0 - anchor.screen.0,
                self.pointer.mouse_position.1 - anchor.screen.1,
            );
            let line_build = self.is_wall_structure_template(&template);
            if line_build && is_point_click_drag(drag_dx, drag_dy) {
                self.place_structure_from_ui(&template, self.align_build_point(end));
                return;
            }
            let start_world = self.placement_origin(Some(anchor));
            if pending.row_drag {
                self.release_build_row(&template, start_world);
                return;
            }
            let pivot = if self.build_grid_mode() == 2 {
                anchor.world
            } else {
                start_world
            };
            let dx = end.x - pivot.x;
            let dz = end.z - pivot.z;
            if placement_screen_drag_exceeds_threshold(drag_dx, drag_dy)
                && (dx.abs() > f32::EPSILON || dz.abs() > f32::EPSILON)
            {
                self.mirror_structure_placement_end();
                self.apply_structure_placement_angle(self.build_drag_yaw(dx, dz));
            }
            let line_end = (line_build
                && (drag_dx * drag_dx + drag_dy * drag_dy).sqrt() > DRAG_TOLERANCE_PX)
                .then(|| self.align_build_point(end));
            self.confirm_structure_placement(&template, start_world, line_end);
            return;
        }

        let shift_down = self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Shift));
        let ctrl_down = self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Control));
        let alt_down = self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Alt));

        let anchor = selection_start_screen.unwrap_or(self.pointer.mouse_position);
        let modern = self.modern_camera_enabled();
        let (region_lo, region_hi) = if modern {
            let region = modern_left_release_region(
                anchor,
                self.pointer.mouse_position,
                self.drag_threshold(),
                marquee_was_visible,
            );
            if region.is_none_or(|(lo, hi)| lo != hi) {
                // A box should never count as the first tap of a double-click.
                self.pointer.last_click_time = None;
                self.pointer.last_click_position = None;
            }
            let Some(region) = region else { return };
            region
        } else {
            left_release_with_threshold(anchor, self.pointer.mouse_position, host_mouse_drag_tolerance_px())
        };
        if region_lo == region_hi {
            // C++'s SelectionXlat and CommandXlat both pick the same point
            // from MetaEvent's region, independent of the live cursor.
            let point = (region_lo.x, region_lo.y);
            let context_click = release_behavior == LeftMouseReleaseBehavior::ContextCommand;
            let target = if context_click {
                self.host_pick_object_at_screen(point, true)
            } else {
                self.host_pick_selection_at_screen(point)
            };
            if context_click {
                let had_selection = !self.ui_selected_ids(self.current_player_id).is_empty();
                let target_is_locally_selectable = target
                    .is_some_and(|object_id| self.is_locally_selectable_click_target(object_id));
                if classic_left_context_action_allowed(
                    had_selection,
                    shift_down,
                    target_is_locally_selectable,
                ) {
                    let world = if point == self.pointer.mouse_position {
                        Some(self.pointer.mouse_world_position)
                    } else {
                        self.mouse_world_position_at_screen(point)
                    };
                    let issued = world.is_some_and(|world| {
                        self.handle_context_click(
                            origin,
                            physical_lmb_gesture,
                            point,
                            world,
                            target,
                        )
                    });
                    self.host.interactive_playability.note_gameplay_order(
                        matches!(origin, MouseInputOrigin::Physical) && !self.host.headless,
                        issued,
                    );
                    if issued {
                        return;
                    }
                }
            }
            if let Some(object_id) = target {
                self.select_left_click_target(object_id, shift_down);
            } else if !context_click
                && alternate_mouse_blank_click_deselects(
                    self.pointer.use_alternate_mouse,
                    shift_down,
                    ctrl_down,
                    alt_down,
                )
            {
                // C++ `SelectionXlat.cpp:930-943` — issuing GUI click is
                // protected by armed command; the *next* blank LMB is
                // protected by the one-click prevent flag.
                if !self.host_consume_prevent_left_click_deselection() {
                    self.host_set_selection(self.current_player_id, Vec::new());
                    self.selection.last_control_group_select = None;
                }
            }
            return;
        }

        // Keep the bounds of a non-point region, including exactly DragTolerance.
        let (garrison_target, boxed, add_to_group, current) = {
            let Some(frame) = self.last_presentation_frame.as_ref() else {
                return;
            };
            let current = self.ui_selected_ids(self.current_player_id);
            let (has_enemy, has_civilian, has_ally, has_local_structure, has_local_infantry) =
                current_selection_box_counts(frame, &current);
            let add_to_group = shift_down
                && !box_selection_must_replace(
                    has_enemy,
                    has_civilian,
                    has_ally,
                    has_local_structure,
                );
            let player_team = frame.local_team();
            let (vw, vh) = self.tactical_viewport_size();
            let viewport = glam::Vec2::new(vw, vh);
            let origin = glam::Vec2::from(self.tactical_viewport_origin());
            let region_lo = region_lo - origin;
            let region_hi = region_hi - origin;
            // Only classic infantry orders can consume a marquee as an
            // enter command. Avoid a second world projection for other drags.
            let garrison_target = if !self.pointer.use_alternate_mouse && has_local_infantry
                && !(modern && shift_down)
            {
                let candidates = frame.garrisonable_building_ids_in_screen_rect(
                    self.displayed_view_matrix(),
                    self.game_logic.view.session_view.camera.projection_matrix,
                    region_lo,
                    region_hi,
                    viewport,
                );
                infantry_garrison_context_takes_region(
                    self.pointer.use_alternate_mouse,
                    has_enemy || has_civilian || has_ally,
                    has_local_infantry,
                    candidates.len(),
                )
                .then(|| candidates[0])
            } else {
                None
            };
            let inv_view_proj = (self.game_logic.view.session_view.camera.projection_matrix
                * self.displayed_view_matrix())
                .inverse();
            let boxed: Vec<ObjectId> = frame
                .box_select_unit_ids_in_screen_rect(
                    player_team,
                    self.displayed_view_matrix(),
                    self.game_logic.view.session_view.camera.projection_matrix,
                    region_lo,
                    region_hi,
                    viewport,
                )
                .into_iter()
                .filter(|&id| {
                    let matches_stack = self.render.render_pipeline.sprite_stack_overlaps_screen_rect(
                        id,
                        inv_view_proj,
                        region_lo,
                        region_hi,
                        viewport,
                    );
                    matches_stack.unwrap_or(true) && !self.host_object_id_blocked_by_opaque_hud(id)
                })
                .collect();
            (garrison_target, boxed, add_to_group, current)
        };

        if let Some(target_id) = garrison_target {
            // C++ `SelectionInfo.cpp:203-205` / `SelectionXlat.cpp:601-610`:
            // leave the click as context garrison-enter instead of replacing
            // the infantry selection with an empty box.
            self.host_admit_user_command(crate::command_system::GameCommand {
                command_type: crate::command_system::CommandType::Enter { target_id },
                player_id: self.current_player_id,
                command_id: 0,
                timestamp: crate::platform::wall_time_now(),
                selected_units: current,
                modifier_keys: crate::command_system::ModifierKeys::default(),
            });
            return;
        }

        // Alternate mouse leaves Ctrl+LMB free. Shift-add and classic
        // force-attack gestures keep their existing behavior.
        let mode = self.marquee_mode();
        if mode == MarqueeMode::Remove {
            if let Some(remaining) = subtract_boxed_units(current, &boxed) {
                self.host_set_selection_no_sound(self.current_player_id, remaining);
                self.selection.last_control_group_select = None;
            }
            return;
        }

        if boxed.is_empty() {
            return;
        }
        let selection = if add_to_group || mode == MarqueeMode::Add {
            let Some(frame) = self.last_presentation_frame.as_ref() else { return };
            let Some(selection) = extend_local_selection(frame, current, boxed) else {
                return;
            };
            selection
        } else {
            boxed
        };
        self.host_set_selection(self.current_player_id, selection);
        // C++ CommandXlat.cpp:326-329 — VoiceSelect via pickAndPlay on
        // MSG_CREATE_SELECTED_GROUP. host_set_selection → select_objects already
        // queues that line. Do not layer an invented UnitSelect beep.
        self.selection.last_control_group_select = None;
    }

    /// Issue a context-sensitive command through Alternate Mouse's RMB route.
    ///
    /// The actual command implementation is shared with the classic-layout
    /// LMB route below; only the physical button policy differs.
    pub(in crate::cnc_game_engine) fn handle_right_click(
        &mut self,
        origin: MouseInputOrigin,
        physical_rmb_gesture: bool,
    ) -> bool {
        if !self.lookat_input_enabled() {
            return false;
        }
        let queue_move = self.modern_camera_enabled()
            && self.pointer.use_alternate_mouse
            && (self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Shift))
                || self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Alt))
                || self.orders.sticky_waypoint_mode);
        if queue_move {
            // Two close waypoints must not be promoted to a guard order.
            self.pointer.last_right_click_time = None;
            self.pointer.last_right_click_screen = None;
        } else if self.host_note_right_double_click()
            && self.host_try_double_click_guard_command(true)
        {
            return true;
        }
        let target = self.find_object_at_cursor(true);
        self.handle_context_click(
            origin,
            physical_rmb_gesture,
            self.pointer.mouse_position,
            self.pointer.mouse_world_position,
            target,
        )
    }

    /// Issue one logical C++ `evaluateContextCommand` action.  Physical gather
    /// evidence is threaded through this exact command path, but only becomes
    /// tracked after GameLogic reports the Gather command actually accepted its
    /// carrier IDs.
    fn handle_context_click(
        &mut self,
        origin: MouseInputOrigin,
        physical_context_gesture: bool,
        screen: (f32, f32),
        mouse_pos: Vec3,
        target: Option<ObjectId>,
    ) -> bool {
        let selected = self.ui_selected_ids(self.current_player_id);
        if selected.is_empty() {
            return false;
        }

        // C++ context-sensitive click residual via CommandSystem:
        // attack / gather / repair / enter / get-repaired / get-healed / move / attack-move.
        let target_object = self.peel_locally_controlled_mine_target(target);
        let ctrl = self.keyboard.meta_force_attack_held
            || self.keyboard.keys_pressed.iter().any(|k| {
                matches!(
                    k,
                    winit::keyboard::Key::Named(winit::keyboard::NamedKey::Control)
                )
            });
        let shift = self.keyboard.keys_pressed.iter().any(|k| {
            matches!(
                k,
                winit::keyboard::Key::Named(winit::keyboard::NamedKey::Shift)
            )
        });
        let alt = self.orders.sticky_waypoint_mode
            || self.keyboard.keys_pressed.iter().any(|k| {
                matches!(
                    k,
                    winit::keyboard::Key::Named(winit::keyboard::NamedKey::Alt)
                )
            });
        // C++ waypoint mode outranks Ctrl force-attack. Do not fail-closed
        // the RMB when Alt/sticky waypoint is on.
        if ctrl && !alt && !self.host_selection_can_force_attack(mouse_pos, target_object) {
            return false;
        }

        let context = crate::command_system::MouseCommandContext {
            world_position: mouse_pos,
            target_object,
            target_presentation: target_object.and_then(|id| self.presentation_target_hint(id)),
            selected_presentation: self.presentation_selected_unit_hints(&selected),
            presentation_box_select_units: Vec::new(),
            presentation_select_similar_units: Vec::new(),
            screen_position: glam::Vec2::new(screen.0, screen.1),
            viewport_size: None,
            world_min: None,
            world_max: None,
            // CommandSystem's `Right` arm represents its logical context
            // command, not the literal OS button.  C++ chooses the physical
            // button in CommandXlat before evaluating this shared action.
            mouse_button: crate::command_system::MouseButton::Right,
            modifier_keys: crate::command_system::ModifierKeys { ctrl, shift, alt },
            is_drag: false,
            drag_start: None,
            drag_end: None,
            drag_start_world: None,
            drag_end_world: None,
        };

        let mut cmd_sys = crate::command_system::CommandSystem::new();
        // C++ MetaBeginForceMove latches force-move until MetaEndForceMove.
        if self.keyboard.meta_force_move_held && !alt && !ctrl {
            cmd_sys.set_mode(crate::command_system::CommandMode::ForceMove);
        }
        // Presentation-only mouse path when frame installed.
        let command = cmd_sys.process_mouse_input(
            &context,
            &selected,
            self.current_player_id,
            self.presentation_mouse_game_logic(),
        );

        let terrain_order = |destination| {
            ground_context_order(
                destination,
                self.host_selection_can_set_rally(),
                self.default_attack_move(&context.selected_presentation),
                shift && self.pointer.use_alternate_mouse && self.modern_camera_enabled(),
            )
        };
        if let Some(mut command) = command {
            let is_force_attack = matches!(
                command.command_type,
                crate::command_system::CommandType::ForceAttackObject { .. }
                    | crate::command_system::CommandType::ForceAttackGround { .. }
            );
            if is_force_attack && !self.host_selection_can_force_attack(mouse_pos, target_object) {
                // C++ evaluateForceAttack DO_COMMAND posts nothing when not possible.
                return false;
            }
            let crate_pickup = target_object
                .and_then(|id| self.presentation_target_hint(id))
                .is_some_and(|hint| hint.is_crate && !hint.is_salvage_crate);
            let target_had_no_context_action = target_object.is_some()
                && matches!(
                    &command.command_type,
                    crate::command_system::CommandType::MoveTo { .. }
                )
                && !crate_pickup
                && !matches!(
                    &command.command_type,
                    crate::command_system::CommandType::DoSalvage { .. }
                );
            // New units may gather inside what stands there.
            let shelter = target_object.filter(|_| target_had_no_context_action).and_then(|id| self.rally_shelter(id));
            if let Some(location) = shelter {
                command.command_type = crate::command_system::CommandType::SetRallyPoint { location };
            } else if let Some(spot) = target_object.filter(|_| target_had_no_context_action)
                .and_then(|id| self.ground_under(id, mouse_pos, &context.selected_presentation))
            {
                command.command_type = terrain_order(spot);
                self.host_admit_context_click_command(command, origin, physical_context_gesture);
                return true;
            } else if target_had_no_context_action {
                // C++ `evaluateContextCommand` returns MSG_INVALID rather
                // than a move when a drawable was under the cursor but had no
                // actionable relationship.  Classic LMB then falls back to
                // selection; Alternate RMB simply does nothing.
                // Crate clicks are the exception: MSG_DO_SALVAGE / move-to-crate.
                return false;
            }
            if let crate::command_system::CommandType::MoveTo { destination, .. } =
                command.command_type
            {
                if target_object.is_none() {
                    // With a frozen presentation, CommandSystem receives no
                    // live world. Recover AUTO_RALLYPOINT from that same
                    // snapshot before the generic MoveTo is admitted.
                    command.command_type = terrain_order(destination);
                } else if self.orders.sticky_auto_attack {
                    command.command_type = crate::command_system::CommandType::AttackMoveTo {
                        destination,
                        max_shots: -1,
                    };
                }
            }
            self.host_admit_context_click_command(command, origin, physical_context_gesture);
            return true;
        }

        // A drawable with no accepted context action is deliberately not
        // converted to a move.  The only C++ fallback move is terrain (no
        // drawable), and that distinction is what lets classic LMB select a
        // friendly object after a failed context probe.
        if target_object.is_some() {
            return false;
        }

        let command_type = terrain_order(mouse_pos);
        self.host_admit_user_command(crate::command_system::GameCommand {
            command_type,
            player_id: self.current_player_id,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            selected_units: self.ui_selected_ids(self.current_player_id),
            modifier_keys: crate::command_system::ModifierKeys::default(),
        });
        // C++ VoiceMove from command_move / command_attack_move pickAndPlay.
        // Do not layer an invented UnitCommand beep.
        true
    }

    /// C++ SelectionXlat.cpp:1007-1023 sees a right-button click before
    /// CommandXlat.  An armed GUI command is cancelled without deselect;
    /// a pending placement also deselects the builder in the original
    /// input scheme. Modern right-click orders keep the builder selected.
    pub(in crate::cnc_game_engine) fn cancel_world_mouse_targeting(&mut self) -> bool {
        if self.orders.pending_map_command.take().is_some() {
            // C++ SelectionXlat.cpp:1007-1013 — RMB cancel is silent.
            self.clear_radius_cursor_overlays();
            #[cfg(feature = "game_client")]
            if let Some(ui) = self.control.game_client.in_game_ui_subsystem_mut() {
                ui.clear_attack_move_to_mode();
            }
            return true;
        }
        if self.orders.pending_structure_placement.is_some() {
            if self.pointer.use_alternate_mouse && self.modern_camera_enabled() {
                // Do not reinterpret a held placement click as a new
                // marquee or a blank deselection when LMB is released.
                self.cancel_area_select_from_control_bar();
            } else {
                self.deselect_world_selection_from_right_click();
            }
            self.cancel_structure_placement_from_ui();
            return true;
        }
        false
    }

    /// C++ SelectionXlat deselects on a short classic-layout RMB click when
    /// no GUI/build target mode owns that click.  RMB drag remains LookAtXlat
    /// scrolling and is filtered by the caller before this method runs.
    pub(in crate::cnc_game_engine) fn deselect_world_selection_from_right_click(&mut self) {
        if !self.ui_selected_ids(self.current_player_id).is_empty() {
            self.host_set_selection(self.current_player_id, Vec::new());
            self.selection.last_control_group_select = None;
        }
    }

    /// Admit a context-click command, retaining physical Gather provenance
    /// across the deferred command phase. The executor's accepted-carrier
    /// event is correlated by exact command fingerprint after that phase;
    /// injected, runtime-host, and AI commands have no physical attempt and
    /// can never enter `physical_gather_carrier_ids`.
    fn host_admit_context_click_command(
        &mut self,
        command: crate::command_system::GameCommand,
        origin: MouseInputOrigin,
        physical_context_gesture: bool,
    ) {
        let physical_attempt = PhysicalGatherAttempt::from_context_click_command(
            &command,
            origin,
            physical_context_gesture,
        );
        if let Some(attempt) = physical_attempt {
            if self.host_physical_gather_evidence_eligible()
                && attempt.player_id == self.local_player_id_for_ui()
            {
                self.orders.pending_physical_gather_attempts.push(attempt);
            }
        }
        self.host_admit_user_command(command);

        // Command execution is deferred to the logic-frame command phase, so
        // no acceptance emitted by this command can already be present here.
        // Consume stale transient events even for nonphysical clicks; exact
        // fingerprint correlation later owns physical evidence.
        let _ = self.host_game_logic_mut().take_accepted_gather_commands();
    }

    /// Consume economy events only from the real ReturningResources deposit
    /// branch. A resource-total delta, passive income, scripted income, or an
    /// untracked/remote carrier is deliberately insufficient.
    pub(in crate::cnc_game_engine) fn host_drain_physical_gather_dropoffs(
        logic: &mut crate::game_logic::GameLogic,
        eligible: bool,
        local_player_id: u32,
        pending_attempts: &mut Vec<PhysicalGatherAttempt>,
        tracked_carriers: &mut HashSet<ObjectId>,
        playability: &mut InteractivePlayabilityEvidence,
    ) {
        // The command phase for this logic step has completed when this
        // post-step hook runs. Correlate executor-confirmed acceptance events
        // with physical input fingerprints retained since admission, then drop
        // every unmatched acceptance so AI/background Gather traffic cannot
        // contaminate a later click.
        let accepted_gathers = logic.take_accepted_gather_commands();
        for event in accepted_gathers {
            if event.player_id != local_player_id {
                continue;
            }
            if let Some(index) = pending_attempts
                .iter()
                .position(|attempt| attempt.matches(&event))
            {
                pending_attempts.remove(index);
                tracked_carriers.extend(event.carrier_ids);
            }
        }
        // User commands admitted since the prior logic step have now either
        // produced their acceptance event above or been rejected. Retaining a
        // rejected attempt would let no later event match it anyway (the
        // fingerprint includes command id, timestamp, player, and target), but
        // dropping it here makes contamination impossible by construction.
        pending_attempts.clear();

        let dropoffs = logic.take_supply_dropoff_events();
        if dropoffs.is_empty() || !eligible {
            return;
        }
        for dropoff in dropoffs {
            let is_tracked_local_deposit = dropoff.carried_amount > 0
                && dropoff.player_id == local_player_id
                && tracked_carriers.contains(&dropoff.carrier_id);
            playability.note_physical_gather_resources(is_tracked_local_deposit);
        }
    }

    /// A physical Gather proof is valid only in a visible, non-headless,
    /// offline match. This intentionally does not infer input provenance from
    /// `CommandSourceType::FromUser` or a runtime-host command name.
    pub(in crate::cnc_game_engine) fn host_physical_gather_evidence_eligible(&self) -> bool {
        !self.host.headless
            && self.runtime_host_window_visible()
            && matches!(self.transition.current_state, GameState::InGame)
            && matches!(
                self.match_view.game_mode,
                Some(
                    crate::game_logic::GameMode::SinglePlayer
                        | crate::game_logic::GameMode::Skirmish
                )
            )
    }
}

fn placement_ground_point(
    anchor: Option<StructurePlacementAnchor>,
    cursor: Vec3,
    modern: bool,
    project: impl FnOnce((f32, f32)) -> Option<Vec3>,
) -> Vec3 {
    match anchor {
        None => cursor,
        Some(press) if modern => press.world,
        Some(press) => project(press.screen).unwrap_or(press.world),
    }
}

#[test]
fn placement_drag_rotates_at_press_and_releases_back_to_hover() {
    let press = StructurePlacementAnchor {
        screen: (240., 200.),
        world: Vec3::new(100., 2., 120.),
    };
    let cursor = Vec3::new(380., 4., 240.);
    let shifted = press.world + Vec3::X * 30.;
    for modern in [false, true] {
        assert_eq!(
            placement_ground_point(None, cursor, modern, |_| unreachable!()),
            cursor
        );
        assert_eq!(
            placement_ground_point(Some(press), cursor, modern, |pixel| {
                assert_eq!(pixel, press.screen);
                Some(shifted)
            }),
            if modern { press.world } else { shifted }
        );
        assert_eq!(
            placement_ground_point(Some(press), cursor, modern, |_| None),
            press.world
        );
    }
}

#[test]
fn modern_build_grid_is_stable_across_ground_quadrants_and_drag() {
    let p = Vec3::new(29.8, 7., -31.);
    let snapped = CnCGameEngine::nearest_grid_point(p);
    assert_eq!(snapped, Vec3::new(30., 7., -30.));
    assert_eq!(
        snapped,
        CnCGameEngine::nearest_grid_point(p + Vec3::new(3., 0., 2.))
    );
    assert_eq!(
        CnCGameEngine::nearest_grid_point(p + Vec3::new(10., 0., 10.)),
        Vec3::new(40., 7., -20.)
    );
    assert_eq!(CnCGameEngine::nearest_grid_point(snapped), snapped);
    let press = StructurePlacementAnchor {
        screen: (50., 90.),
        world: p,
    };
    let origin = placement_ground_point(Some(press), Vec3::ZERO, true, |_| None);
    assert_eq!(CnCGameEngine::nearest_grid_point(origin), snapped);
}

#[test]
fn modern_build_grid_chain_tracks_rows_and_repeats_intervals_without_height_drift() {
    type Game = CnCGameEngine;
    let previous = Vec3::new(-60., 50., 20.);
    let last = Vec3::new(0., 5., 80.);
    let sites = [Some(last), Some(previous)];
    let next = Game::aligned_grid_point(Vec3::new(69., 18., 149.), sites);
    assert_eq!(next, Vec3::new(60., 18., 140.));
    assert_eq!(Game::grid_row_length(next, Some(last)), 6.);
    let turn = Game::aligned_grid_point(Vec3::new(68., 11., 28.), sites);
    assert_eq!(turn, Vec3::new(60., 11., 20.));
    assert_eq!(Game::grid_row_length(turn, Some(last)), -6.);
    let free = Vec3::new(80., 11., 120.);
    assert_eq!(Game::aligned_grid_point(free, sites), free);
    assert_eq!(Game::grid_row_length(free, Some(last)), 0.);
    assert_eq!(Game::aligned_grid_point(next, [None; 2]), next);
}
