//! Modern single-player input. Hold future clicks here until the receiving
//! actors are free. Only real, ready commands enter the normal recorder and
//! simulation queue. No clock, input polling or AI changes in the executor.
use super::CnCGameEngine;
use crate::command_system::{CommandType, GameCommand};
use crate::game_logic::{AIState, GameLogic, GameMode, Object, ObjectId};
use glam::Vec3;
use std::collections::HashSet;
use winit::keyboard::{Key, NamedKey};

#[derive(Default)]
pub(super) struct PlannedOrders(Vec<PlannedOrder>);

struct PlannedOrder {
    command: GameCommand,
    // Freeze the point clicked. Rendering future targets must never track a
    // moving enemy through shroud.
    point: Vec3,
}

/// Alt + secondary drag lays out a line of ordinary move commands. Freeze the
/// membership and approach direction on press so units moving under the cursor
/// cannot reshuffle their slots every frame. The normal pathfinder owns arrival.
pub(super) struct FormationDrag {
    anchor: Vec3,
    selected: Vec<ObjectId>,
    movers: Vec<(ObjectId, Vec3)>,
    spacing: f32,
}

impl FormationDrag {
    pub(super) fn eligible(world: &GameLogic, id: ObjectId) -> Option<&Object> {
        let actor = world.host_object(id)?;
        (world.is_object_locally_controlled(id)
            && actor.can_move()
            && !actor.is_contained()
            && !actor.is_kind_of(crate::game_logic::KindOf::Aircraft)
            && !actor.is_kind_of(crate::game_logic::KindOf::IgnoredInGui)
            && actor.get_position().is_finite())
            .then_some(actor)
    }

    fn capture(world: &GameLogic, selected: Vec<ObjectId>, anchor: Vec3) -> Option<Self> {
        let mut spacing = 12_f32;
        let mut movers = Vec::new();
        for &id in &selected {
            if let Some(actor) = Self::eligible(world, id) {
                spacing = spacing.max(actor.selection_radius * 2. + 2.);
                movers.push((id, actor.get_position()));
            }
        }
        (anchor.is_finite() && spacing.is_finite() && movers.len() >= 2)
            .then_some(Self { anchor, selected, movers, spacing })
    }

    fn destinations(&self, end: Vec3, (min, max): (Vec3, Vec3)) -> Vec<(ObjectId, Vec3)> {
        let delta = Vec3::new(end.x - self.anchor.x, 0., end.z - self.anchor.z);
        let length = delta.length();
        if !end.is_finite() || !length.is_finite() || length < 1. {
            return Vec::new();
        }
        let axis = delta / length;
        let center = (self.anchor + end) * 0.5;
        let mut toward = Vec3::Y.cross(axis);
        let count = self.movers.len();
        let group = self.movers.iter().map(|(_, p)| *p).sum::<Vec3>() / count as f32;
        if (group - center).dot(toward) < 0. {
            toward = -toward;
        }
        let columns = ((length / self.spacing).floor() as usize).min(count - 1) + 1;
        let step = length / columns.saturating_sub(1).max(1) as f32;
        let mut slots = self.movers.clone();
        // Units nearest the front take the first rank. Preserve left/right
        // order inside each rank to avoid crossing on the approach.
        let order = |axis: Vec3| move |a: &(ObjectId, Vec3), b: &(ObjectId, Vec3)| {
            a.1.dot(axis).total_cmp(&b.1.dot(axis)).then(a.0.0.cmp(&b.0.0))
        };
        if columns < count {
            slots.sort_unstable_by(order(toward));
        }
        for (rank, row) in slots.chunks_mut(columns).enumerate() {
            row.sort_unstable_by(order(axis));
            let midpoint = (row.len() - 1) as f32 * 0.5;
            for (i, (_, pos)) in row.iter_mut().enumerate() {
                *pos = center + axis * ((i as f32 - midpoint) * step)
                    + toward * (rank as f32 * self.spacing);
            }
        }
        // Translate the whole shape near an edge. Clamping each unit would
        // collapse an entire rank onto the same cell.
        let low = slots.iter().fold(center, |p, (_, q)| p.min(*q));
        let high = slots.iter().fold(center, |p, (_, q)| p.max(*q));
        if high.x - low.x > max.x - min.x || high.z - low.z > max.z - min.z {
            return Vec::new();
        }
        let shift = Vec3::new(
            (min.x - low.x).max(0.) + (max.x - high.x).min(0.),
            0.,
            (min.z - low.z).max(0.) + (max.z - high.z).min(0.),
        );
        for (_, point) in &mut slots {
            *point += shift;
        }
        slots
    }
}

fn order_point(order: &CommandType, click: Vec3) -> Option<Vec3> {
    use CommandType::*;
    match order {
        AddWaypoint { destination }
        | MoveTo { destination, .. }
        | AttackMoveTo { destination, .. }
        | ForceMoveTo { destination } => Some(*destination),
        DozerConstruct { location, .. } => Some(*location),
        DozerConstructLineFacing { start, .. } => Some(*start),
        Repair { .. }
        | GetRepaired { .. }
        | GetHealed { .. }
        | ResumeConstruction { .. }
        | AttackObject { .. }
        | ForceAttackObject { .. } => Some(click),
        _ => None,
    }
}

fn replaces_plan(order: &CommandType) -> bool {
    use CommandType::*;
    order_point(order, Vec3::ZERO).is_some()
        || matches!(
            order,
            Stop | Guard { .. }
                | Scatter
                | Patrol
                | Enter { .. }
                | Gather { .. }
                | ForceAttackGround { .. }
                | CaptureBuilding { .. }
                | DozerCancelConstruct { .. }
        )
}

fn busy(actor: &Object, append_movement: bool) -> bool {
    actor.dozer_task_build_target().is_some()
        || actor.dozer_task_repair_target().is_some()
        || (!append_movement && actor.waiting_for_path)
        || match actor.ai_state() {
            AIState::Moving => !append_movement,
            AIState::Attacking
            | AIState::AttackMoving
            | AIState::Constructing
            | AIState::Repairing
            | AIState::SeekingRepair
            | AIState::SeekingHealing
            | AIState::Entering
            | AIState::Capturing
            | AIState::Exiting => true,
            _ => false,
        }
}

impl PlannedOrders {
    pub(super) fn clear_for(&mut self, actors: &[ObjectId]) {
        self.0.retain_mut(|entry| {
            entry
                .command
                .selected_units
                .retain(|id| !actors.contains(id));
            !entry.command.selected_units.is_empty()
        });
    }

    pub(super) fn points(&self, actor: ObjectId) -> impl Iterator<Item = Vec3> + '_ {
        self.0
            .iter()
            .filter(move |entry| entry.command.selected_units.contains(&actor))
            .map(|entry| entry.point)
    }

    #[cfg(gpui_menu_native)]
    pub(super) fn site_waiting_at(&self, point: Vec3) -> bool {
        self.0.iter().any(|entry| {
            matches!(entry.command.command_type, CommandType::DozerConstruct { .. })
                && (entry.point.x - point.x).abs() < 0.1
                && (entry.point.z - point.z).abs() < 0.1
        })
    }

    #[cfg(gpui_menu_native)]
    pub(super) fn waiting_sites(&self, builder: ObjectId) -> impl Iterator<Item = Vec3> + '_ {
        self.0.iter().filter(move |entry| {
            entry.command.selected_units.as_slice() == [builder]
                && matches!(entry.command.command_type, CommandType::DozerConstruct { .. })
        }).map(|entry| entry.point)
    }

    #[cfg(gpui_menu_native)]
    pub(super) fn undo_waiting_site(&mut self, builder: ObjectId) -> bool {
        let Some(index) = self.0.iter().rposition(|entry| {
            entry.command.selected_units.as_slice() == [builder]
                && matches!(entry.command.command_type, CommandType::DozerConstruct { .. })
        }) else { return false };
        self.0.remove(index);
        true
    }

    fn wait_for_previous(&self, world: &GameLogic, command: &GameCommand) -> bool {
        let append = matches!(command.command_type, CommandType::AddWaypoint { .. });
        // Native ADD_WAYPOINT appends to a moving unit's real FollowPath.
        // Never convert a construction, repair or attack into a move.
        command.selected_units.iter().any(|&id| {
            self.points(id).next().is_some()
                || world
                    .host_object(id)
                    .is_some_and(|actor| busy(actor, append))
                || world.command_queue.iter().any(|earlier| {
                    earlier.selected_units.contains(&id)
                        && replaces_plan(&earlier.command_type)
                        && !(append
                            && matches!(
                                earlier.command_type,
                                CommandType::MoveTo { .. } | CommandType::AddWaypoint { .. }
                            ))
                })
        })
    }

    fn ready(&mut self, world: &GameLogic) -> Vec<GameCommand> {
        let mut ready = Vec::new();
        let mut occupied = HashSet::new();
        // Keep group destinations together. Independent selections progress
        // concurrently, even when an earlier group is still busy.
        self.0.retain_mut(|entry| {
            let command = &mut entry.command;
            command.selected_units.retain(|&id| {
                world.is_object_locally_controlled(id)
                    && world.host_object(id).is_some_and(|actor| actor.is_alive())
            });
            if command.selected_units.is_empty() {
                return false;
            }
            let blocked = command.selected_units.iter().any(|id| {
                occupied.contains(id)
                    || world
                        .host_object(*id)
                        .is_some_and(|actor| busy(actor, false))
            });
            occupied.extend(command.selected_units.iter().copied());
            if !blocked {
                ready.push(command.clone());
            }
            blocked
        });
        ready
    }
}

impl CnCGameEngine {
    fn can_draw_formation(&self) -> bool {
        self.modern_production_enabled()
            && self.use_alternate_mouse
            && !self.presentation_or_boot_in_replay_game()
            && self.lookat_input_enabled()
            && !self.game_logic.cinematic_letterbox()
            && !self.chat_panel.is_open()
            && !self.is_mmb_rotating
            && !self.host_is_selecting()
            && !self.host_quit_menu_blocks_world_selection()
            && !self.sticky_waypoint_mode
            && !self.meta_force_move_held
            && !self.meta_force_attack_held
            && self.pending_map_command.is_none()
            && self.pending_structure_placement.is_none()
            && !self.keys_pressed.contains(&Key::Named(NamedKey::Control))
            && !self.keys_pressed.contains(&Key::Named(NamedKey::Shift))
    }

    pub(super) fn begin_formation_drag(&self) -> Option<FormationDrag> {
        if !self.keys_pressed.contains(&Key::Named(NamedKey::Alt))
            || !self.can_draw_formation()
            || self.host_pick_hover_object_at_cursor().is_some()
        {
            return None;
        }
        #[cfg(feature = "game_client")]
        if self.game_client.in_game_ui_subsystem().is_some_and(|ui| ui.is_in_attack_move_to_mode()) {
            return None;
        }
        FormationDrag::capture(
            &self.game_logic,
            self.ui_selected_ids(self.current_player_id),
            self.mouse_world_position_at_screen(self.mouse_position)?,
        )
    }

    fn live_formation_slots(&self) -> Option<Vec<(ObjectId, Vec3)>> {
        let drag = self.look_at_modes.formation_drag.as_ref()?;
        let (x, y) = self.mouse_position;
        let (sx, sy) = self.rmb_scroll_anchor?;
        if !self.can_draw_formation()
            || !self.mouse_cursor_seen
            || !self.inside_tactical_view((x, y))
            || (x - sx).abs().max((y - sy).abs()) <= self.modern_setting("ModernDrag", 0) as f32
            || self.host_pixel_blocked_by_opaque_window((x, y))
            || self.ui_selected_ids(self.current_player_id) != drag.selected
        {
            return None;
        }
        let end = self.mouse_world_position_at_screen((x, y))?;
        let mut slots = drag.destinations(end, self.presentation_world_bounds());
        for (id, destination) in &mut slots {
            FormationDrag::eligible(&self.game_logic, *id)?;
            destination.y = self.sample_presentation_height_under(*destination);
        }
        (!slots.is_empty()).then_some(slots)
    }

    #[cfg(feature = "game_client")]
    pub(super) fn formation_drag_preview(
        &self,
    ) -> Vec<crate::presentation_frame::waypoint_overlay::WaypointOverlayPath> {
        let Some(slots) = self.live_formation_slots() else { return Vec::new() };
        slots.into_iter().map(|(_, position)| {
            construction_outline(position, std::f32::consts::FRAC_PI_4, (3.5, 3.5, true))
        }).collect()
    }

    pub(super) fn finish_formation_drag(&mut self) -> bool {
        let Some(slots) = self.live_formation_slots() else { return false };
        let player = self.current_player_id;
        let selected = self.ui_selected_ids(player);
        let timestamp = crate::platform::wall_time_now();
        // The recorder resolves the selected group at command execution.
        // Keep each move replayable without changing the visible selection.
        for (index, (id, destination)) in slots.into_iter().enumerate() {
            self.host_admit_selection_command(player, vec![id], false);
            let command = GameCommand {
                command_type: CommandType::MoveTo { destination, waypoints: Vec::new() },
                player_id: player,
                command_id: 0,
                timestamp,
                selected_units: vec![id],
                modifier_keys: Default::default(),
            };
            if index == 0 {
                self.host_admit_user_command(command);
            } else {
                self.planned_orders.clear_for(&[id]);
                self.host_queue_command(command);
            }
        }
        self.host_admit_selection_command(player, selected, false);
        true
    }

    pub(super) fn modern_shift_order(&self) -> bool {
        self.modern_camera_enabled()
            && self.keys_pressed.contains(&Key::Named(NamedKey::Shift))
            && self.live_multiplayer.is_none()
            && matches!(
                self.game_logic.game_mode(),
                GameMode::SinglePlayer | GameMode::Skirmish
            )
    }

    pub(super) fn plan_user_order(&mut self, command: GameCommand, append: bool) -> Option<GameCommand> {
        if !replaces_plan(&command.command_type) {
            return Some(command);
        }
        if append
            && command.player_id == self.local_player_id_for_ui()
            && let Some(point) = order_point(&command.command_type, self.mouse_world_position)
            && self
                .planned_orders
                .wait_for_previous(&self.game_logic, &command)
        {
            self.planned_orders.0.push(PlannedOrder { command, point });
            return None;
        }
        if !matches!(command.command_type, CommandType::AddWaypoint { .. }) {
            self.planned_orders.clear_for(&command.selected_units);
        }
        Some(command)
    }

    pub(super) fn issue_ready_orders(&mut self) {
        if self.planned_orders.0.is_empty() {
            return;
        }
        if !self.modern_camera_enabled()
            || self.live_multiplayer.is_some()
            || !matches!(
                self.game_logic.game_mode(),
                GameMode::SinglePlayer | GameMode::Skirmish
            )
        {
            self.planned_orders = Default::default();
            return;
        }
        if !self.host_effective_input_enabled() || !self.game_logic.command_queue.is_empty() {
            return;
        }
        for order in self.planned_orders.ready(&self.game_logic) {
            // C++ replay messages resolve the issuing player's selection at
            // dispatch. A queued order can mature long after the human selects
            // a different squad. Preserve both lists without changing the HUD.
            let player = order.player_id;
            let current = self.ui_selected_ids(player);
            if current == order.selected_units {
                self.host_queue_command(order);
            } else {
                self.host_admit_selection_command(player, order.selected_units.clone(), false);
                self.host_queue_command(order);
                self.host_admit_selection_command(player, current, false);
            }
        }
    }
}

// Use ProductionExitUpdate's actual local X/Y floor coordinates. Factories
// often open on a side, not along local +X. Ignore a zero/vertical-only exit.
#[cfg(feature = "game_client")]
fn factory_exit_arrow(
    origin: Vec3,
    facing: f32,
    start: [f32; 3],
    rally: [f32; 3],
) -> Option<[Vec3; 4]> {
    let hull = glam::Mat4::from_rotation_y(facing);
    let point =
        |[x, y, _]: [f32; 3]| origin + Vec3::Y * 1.5 + hull.transform_vector3(Vec3::new(x, 0., y));
    let start = point(start);
    let end = point(rally);
    let direction = (end - start).try_normalize()?;
    let tip = end + direction * 12.;
    let side = direction.cross(Vec3::Y) * 5.;
    let base = tip - direction * 7.;
    Some([start, tip, base + side, base - side])
}

/// A queued blueprint has no simulation object yet. Draw its authored
/// footprint with the same local +X to -Z rotation as placement legality.
#[cfg(feature = "game_client")]
fn construction_outline(
    center: Vec3,
    orientation: f32,
    (major, minor, is_box): (f32, f32, bool),
) -> crate::presentation_frame::waypoint_overlay::WaypointOverlayPath {
    use crate::presentation_frame::waypoint_overlay::{WaypointOverlayPath, WaypointPathStyle};
    let rotation = glam::Quat::from_rotation_y(orientation);
    let world = |x, z| center + rotation * Vec3::new(x, 1.5, z);
    let (origin, goals) = if is_box {
        let start = world(-major, -minor);
        (start, vec![world(major, -minor), world(major, minor), world(-major, minor), start])
    } else {
        let start = world(major, 0.);
        let mut goals = Vec::with_capacity(24);
        for i in 1..24 {
            let (sin, cos) = (std::f32::consts::TAU * i as f32 / 24.).sin_cos();
            goals.push(world(major * cos, major * sin));
        }
        goals.push(start);
        (start, goals)
    };
    WaypointOverlayPath { origin, goals, style: WaypointPathStyle::Rally }
}

#[cfg(feature = "game_client")]
impl CnCGameEngine {
    fn modern_route_cursor(&self, hovered: Option<ObjectId>) -> Option<Vec3> {
        if !self.modern_shift_order()
            || !self.use_alternate_mouse
            || self.game_logic.selected_objects.is_empty()
            || self.pending_map_command.is_some()
            || self.pending_structure_placement.is_some()
            || self.meta_force_move_held
            || self.keys_pressed.contains(&Key::Named(NamedKey::Control))
            || self.is_dragging
            || self.is_rmb_scrolling
            || self.is_mmb_rotating
            || !self.mouse_cursor_seen
            || hovered.is_some()
            || !self.host_effective_input_enabled()
            || self.game_logic.cinematic_letterbox()
            || self.host_quit_menu_blocks_world_selection()
            || self.chat_panel.is_open()
        {
            return None;
        }
        if !self.inside_tactical_view(self.mouse_position)
            || self.host_pixel_blocked_by_opaque_window(self.mouse_position)
        {
            return None;
        }
        self.mouse_world_position_at_screen(self.mouse_position)
    }

    pub(super) fn modern_order_paths(
        &self,
        hovered: Option<ObjectId>,
    ) -> Vec<crate::presentation_frame::waypoint_overlay::WaypointOverlayPath> {
        use crate::presentation_frame::waypoint_overlay::{WaypointOverlayPath, WaypointPathStyle};
        let mut paths = self.planned_orders.paths(
            &self.game_logic, hovered, self.modern_route_cursor(hovered),
        );
        if let Some(preview) = self.pending_structure_placement.as_ref()
            && let Some(exit) = self
                .game_logic
                .get_templates()
                .get(&preview.template)
                .and_then(|template| template.production_exit_metadata)
            && let Some([start, tip, left, right]) = factory_exit_arrow(
                self.placement_origin(preview.anchor),
                preview.facing,
                exit.unit_create_point,
                exit.natural_rally_point,
            )
        {
            // Direction only. The authoritative pathfinder still chooses the
            // exact walkable cell for the produced unit after it emerges.
            paths.push(WaypointOverlayPath {
                origin: start,
                goals: vec![tip],
                style: WaypointPathStyle::Rally,
            });
            paths.push(WaypointOverlayPath {
                origin: left,
                goals: vec![tip, right],
                style: WaypointPathStyle::Rally,
            });
        }
        paths
    }
}

#[cfg(feature = "game_client")]
impl PlannedOrders {
    fn paths(
        &self,
        world: &GameLogic,
        hovered: Option<ObjectId>,
        cursor: Option<Vec3>,
    ) -> Vec<crate::presentation_frame::waypoint_overlay::WaypointOverlayPath> {
        use crate::presentation_frame::waypoint_overlay::{
            self, WaypointOverlayPath, WaypointPathStyle,
        };
        // Preserve Pathfinder/Listening Outpost reveal rules while showing
        // selected friendly routes outside the original Alt plotting mode.
        let mut paths = waypoint_overlay::capture(world, false, hovered);
        // One tentative leg for the whole group. A separate line from every
        // soldier would bury the terrain when ordering a large formation.
        let mut preview_sum = Vec3::ZERO;
        let mut preview_count = 0usize;
        for &id in &world.selected_objects {
            let Some(actor) = world.host_object(id) else {
                continue;
            };
            if !world.is_object_locally_controlled(id)
                || !actor.is_alive()
                || actor.is_kind_of(crate::game_logic::KindOf::IgnoredInGui)
            {
                continue;
            }
            if let Some(rally) = actor.rally_point_for_exit().filter(|p| p.is_finite()) {
                // Lift slightly above the terrain to keep the line legible.
                paths.push(WaypointOverlayPath {
                    origin: actor.get_position() + Vec3::Y,
                    goals: vec![rally + Vec3::Y],
                    style: WaypointPathStyle::Rally,
                });
            }
            let mut goals = waypoint_overlay::active_goals(actor)
                .unwrap_or_default()
                .to_vec();
            // Ordinary moves have no FollowPath list. Start at the live
            // optimized cursor so a turn never draws back to an old cell.
            // Keep group selections readable by showing explicit plans only.
            if goals.is_empty() && world.selected_objects.len() == 1
                && matches!(actor.ai_state(), AIState::Moving)
                && actor.movement.target_position.is_some()
                && !actor.waiting_for_path
            {
                let movement = &actor.movement;
                goals.extend(movement.path.iter_from_raw(movement.path_cursor.current())
                    .take(waypoint_overlay::MAX_RIBBON_GOALS)
                    .map(|(_, node)| node.position));
            }
            let mut pending = self.points(id).peekable();
            let preview = cursor.is_some() && actor.can_move() && !actor.is_contained();
            if goals.is_empty() && (pending.peek().is_some() || preview) {
                let construction = actor
                    .dozer_task_build_target()
                    .filter(|&target| world.is_object_locally_controlled(target))
                    .and_then(|target| world.host_object(target))
                    .map(|building| building.get_position());
                let moving = actor.waiting_for_path
                    || matches!(actor.ai_state(), AIState::Moving | AIState::AttackMoving);
                if pending.peek().is_some() || moving {
                    goals.extend(construction.or(actor.requested_destination));
                } else {
                    goals.extend(construction);
                }
            }
            goals.extend(pending);
            if preview {
                preview_sum += goals.last().copied().unwrap_or_else(|| actor.get_position());
                preview_count += 1;
            }
            if !goals.is_empty() {
                paths.push(WaypointOverlayPath {
                    origin: actor.get_position(),
                    goals,
                    style: WaypointPathStyle::ModernRoute,
                });
            }
        }
        if let Some(cursor) = cursor.filter(|p| p.is_finite() && preview_count > 0) {
            let origin = preview_sum / preview_count as f32;
            if origin.distance_squared(cursor) > 1. {
                paths.push(WaypointOverlayPath {
                    origin: origin + Vec3::Y,
                    goals: vec![cursor + Vec3::Y],
                    style: WaypointPathStyle::Rally,
                });
            }
        }
        for order in &self.0 {
            if let CommandType::DozerConstruct { template_name, location, orientation } =
                &order.command.command_type
                && order.command.selected_units.iter().any(|id| {
                    world.selected_objects.contains(id)
                        && world.is_object_locally_controlled(*id)
                        && world.host_object(*id).is_some_and(|actor| actor.is_alive())
                })
            {
                paths.push(construction_outline(
                    *location, *orientation, world.structure_place_footprint(template_name),
                ));
            }
        }
        paths
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    #[cfg(feature = "game_client")]
    #[test]
    fn placement_arrow_tracks_the_authored_factory_door_while_rotating() {
        let spawn = [0., -25., 0.];
        let rally = [0., -60., 0.];
        let [start, tip, _, _] = factory_exit_arrow(Vec3::ZERO, 0., spawn, rally).unwrap();
        assert_eq!(start.z, -25.);
        assert!(tip.z < -60.);
        let [_, tip, _, _] =
            factory_exit_arrow(Vec3::ZERO, std::f32::consts::FRAC_PI_2, spawn, rally).unwrap();
        assert!(tip.x < -60. && tip.z.abs() < 1e-4);
        assert_eq!(factory_exit_arrow(Vec3::ZERO, 0., spawn, spawn), None);
    }

    fn fixture() -> GameLogic {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Local", true));
        for id in [ObjectId(7), ObjectId(8)] {
            let mut template = ThingTemplate::new("PlannedOrdersFixture");
            template.set_health(100.);
            template.add_kind_of(KindOf::Vehicle);
            let mut actor = Object::new(template, id, Team::USA);
            actor.owner_player_id = Some(0);
            world.add_object(actor);
        }
        world
    }

    fn click(actor: u32, command_type: CommandType) -> GameCommand {
        GameCommand {
            command_type,
            player_id: 0,
            command_id: 0,
            timestamp: std::time::SystemTime::UNIX_EPOCH,
            selected_units: vec![ObjectId(actor)],
            modifier_keys: Default::default(),
        }
    }

    #[test]
    fn formation_drag_preserves_unit_order_and_rejects_a_tap_or_single_unit() {
        let mut world = fixture();
        let place = |world: &mut GameLogic, id, pos| {
            let (actor, partition) = world.host_object_and_partition_mut(ObjectId(id)).unwrap();
            actor.set_position_with_partition_owner(pos, 0, &mut Default::default(), partition);
        };
        place(&mut world, 7, Vec3::new(90., 0., 20.));
        place(&mut world, 8, Vec3::new(10., 0., 20.));
        let left = Vec3::new(20., 0., 60.);
        let right = Vec3::new(100., 0., 60.);
        let bounds = (Vec3::ZERO, Vec3::splat(150.));
        assert!(FormationDrag::capture(&world, vec![ObjectId(7)], left).is_none());
        let drag = FormationDrag::capture(&world, vec![ObjectId(7), ObjectId(8)], left).unwrap();
        assert!(drag.destinations(left, bounds).is_empty());
        assert_eq!(drag.destinations(right, bounds), [(ObjectId(8), left), (ObjectId(7), right)]);
        // The same preview must remain stable while the units cross.
        place(&mut world, 7, Vec3::ZERO);
        assert_eq!(drag.destinations(right, bounds)[1], (ObjectId(7), right));
        assert!(world.command_queue.is_empty());
        world.host_object_mut(ObjectId(7)).unwrap().owner_player_id = Some(2);
        assert!(FormationDrag::eligible(&world, ObjectId(7)).is_none());
    }

    #[test]
    fn formation_drag_offsets_rows_at_map_edges_without_piling_up() {
        let drag = FormationDrag {
            anchor: Vec3::new(12., 0., 2.),
            movers: (0..5).map(|i| (ObjectId(i), Vec3::new(12. * i as f32, 0., 0.))).collect(),
            selected: (0..5).map(ObjectId).collect(),
            spacing: 12.,
        };
        let slots = drag.destinations(Vec3::new(24., 0., 2.), (Vec3::ZERO, Vec3::splat(80.)));
        assert_eq!(slots.len(), 5);
        for (i, (_, pos)) in slots.iter().enumerate() {
            assert!(pos.z >= 0. && pos.z <= 24.);
            for (_, earlier) in &slots[..i] {
                assert!(earlier.distance(*pos) >= drag.spacing);
            }
        }
        assert_eq!(slots[4].1.x, 18.);
    }

    #[test]
    fn mixed_shift_orders_follow_the_assigned_builder_and_independent_groups() {
        let mut world = fixture();
        let builder = ObjectId(7);
        let build = CommandType::DozerConstruct {
            template_name: "Factory".into(),
            location: Vec3::X * 50.,
            orientation: 1.2,
        };
        let repair = CommandType::Repair {
            target_id: ObjectId(8),
        };
        let attack = CommandType::AttackObject {
            target_id: ObjectId(9),
        };
        let mut plan = PlannedOrders::default();
        assert!(!plan.wait_for_previous(&world, &click(7, build.clone())));
        world.command_queue.push_back(click(7, build.clone()));
        assert!(plan.wait_for_previous(&world, &click(7, repair.clone())));
        world.command_queue.clear();
        world
            .host_object_mut(builder)
            .unwrap()
            .set_dozer_task_build_target(Some(ObjectId(8)));
        for (actor, kind) in [(7, repair.clone()), (7, build.clone()), (8, attack.clone())] {
            plan.0.push(PlannedOrder {
                command: click(actor, kind),
                point: Vec3::Z,
            });
        }
        assert_eq!(plan.ready(&world)[0].command_type, attack);
        assert!(plan.ready(&world).is_empty());
        world
            .host_object_mut(builder)
            .unwrap()
            .set_dozer_task_build_target(None);
        let ready = plan.ready(&world);
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].command_type, repair);
        assert_eq!(plan.ready(&world)[0].command_type, build);
        assert!(plan.ready(&world).is_empty());
    }

    #[test]
    #[cfg(feature = "game_client")]
    fn modern_route_only_shows_remaining_bends_of_one_selected_mover() {
        let mut world = fixture();
        let id = ObjectId(7);
        let unit = world.host_object_mut(id).unwrap();
        unit.set_ai_state(
            AIState::Moving,
            1,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        let bend = Vec3::X * 15.;
        let end = bend + Vec3::Z * 60.;
        unit.movement.path.push(Vec3::ZERO);
        unit.movement.path.push(bend);
        unit.movement.path.push(end);
        unit.movement.path_cursor = unit.movement.path.cursor_at_ordinal(1);
        unit.movement.target_position = Some(bend);
        world.selected_objects = vec![id];
        let plan = PlannedOrders::default();
        assert_eq!(plan.paths(&world, None, None)[0].goals, [bend, end]);
        let unit = world.host_object_mut(id).unwrap();
        unit.movement.path_cursor.advance(&unit.movement.path);
        assert_eq!(plan.paths(&world, None, None)[0].goals, [end]);
        world.selected_objects.push(ObjectId(8));
        assert!(plan.paths(&world, None, None).is_empty());
    }

    #[test]
    #[cfg(feature = "game_client")]
    fn planned_routes_extend_live_waypoints_and_outlive_neither_stop_nor_selection() {
        let mut world = fixture();
        let actor = ObjectId(7);
        let first = Vec3::X * 50.;
        let next = Vec3::Z * 70.;
        world
            .host_object_mut(actor)
            .unwrap()
            .unit_ai_runtime
            .start_follow_path(vec![first]);
        world.selected_objects = vec![actor];
        let mut plan = PlannedOrders::default();
        let mut command = click(
            7,
            CommandType::AttackMoveTo {
                destination: next,
                max_shots: -1,
            },
        );
        command.selected_units.push(ObjectId(8));
        plan.0.push(PlannedOrder {
            command,
            point: next,
        });
        assert_eq!(plan.paths(&world, None, None)[0].goals, [first, next]);
        let pointer = Vec3::new(60., 0., 90.);
        let paths = plan.paths(&world, None, Some(pointer));
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[1].origin, next + Vec3::Y);
        assert_eq!(paths[1].goals, [pointer + Vec3::Y]);
        assert_eq!(plan.points(actor).collect::<Vec<_>>(), [next]);
        world.selected_objects.clear();
        assert!(plan.paths(&world, None, Some(pointer)).is_empty());
        plan.clear_for(&[actor]);
        world.selected_objects.push(actor);
        assert_eq!(plan.paths(&world, None, None)[0].goals, [first]);
        assert_eq!(plan.ready(&world)[0].selected_units, [ObjectId(8)]);
    }

    #[cfg(gpui_menu_native)]
    #[test]
    fn modern_undo_waiting_site_is_scoped_to_one_builder_and_never_removes_moves() {
        let mut plan = PlannedOrders::default();
        for (id, x) in [(7, 1.), (7, 2.), (8, 3.)] {
            let location = Vec3::X * x;
            plan.0.push(PlannedOrder {
                command: click(id, CommandType::DozerConstruct {
                    template_name: "Factory".into(), location, orientation: 0.,
                }),
                point: location,
            });
        }
        plan.0.push(PlannedOrder {
            command: click(7, CommandType::MoveTo { destination: Vec3::Z, waypoints: vec![] }),
            point: Vec3::Z,
        });
        assert!(plan.undo_waiting_site(ObjectId(7)));
        assert_eq!(plan.waiting_sites(ObjectId(7)).collect::<Vec<_>>(), [Vec3::X]);
        assert!(plan.undo_waiting_site(ObjectId(7)));
        assert!(!plan.undo_waiting_site(ObjectId(7)));
        assert_eq!(plan.points(ObjectId(7)).collect::<Vec<_>>(), [Vec3::Z]);
        assert_eq!(plan.waiting_sites(ObjectId(8)).collect::<Vec<_>>(), [Vec3::X * 3.]);
    }

    #[test]
    #[cfg(feature = "game_client")]
    fn queued_blueprints_rotate_and_disappear_on_cancel() {
        let location = Vec3::new(40., 8., 70.);
        let facing = std::f32::consts::FRAC_PI_2;
        let outline = construction_outline(location, facing, (30., 10., true));
        assert!(outline.origin.abs_diff_eq(Vec3::new(30., 9.5, 100.), 0.001));
        assert_eq!(outline.goals.last(), Some(&outline.origin));
        let circle = construction_outline(location, facing, (16., 16., false));
        assert_eq!(circle.goals.last(), Some(&circle.origin));
        assert!(circle.goals.iter().all(|p| (p.distance(location + Vec3::Y * 1.5) - 16.).abs() < 0.001));
        let mut world = fixture();
        let mut plan = PlannedOrders::default();
        plan.0.push(PlannedOrder {
            command: click(7, CommandType::DozerConstruct {
                template_name: "Factory".into(), location, orientation: facing,
            }),
            point: location,
        });
        world.selected_objects = vec![ObjectId(8)];
        assert!(plan.paths(&world, None, None).is_empty());
        world.selected_objects = vec![ObjectId(7)];
        assert_eq!(plan.paths(&world, None, None).len(), 2);
        plan.clear_for(&world.selected_objects);
        assert!(plan.paths(&world, None, None).is_empty());
    }
}
