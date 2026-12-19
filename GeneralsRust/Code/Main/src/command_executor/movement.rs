//! Movement, waypoints, formation travel, patrol, and scatter.
#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;
use crate::command_system::{
    CommandResult, CommandType, DropTarget, GameCommand, GuardTarget, PowerTarget,
    SpecialPowerType, WeaponSlot, WeaponTarget,
};
use crate::game_logic::game_logic::AudioEventRequest;
use crate::game_logic::{
    radar_notifications::RadarKind, AIState, GameLogic, KindOf, ObjectId, ObjectType,
    PendingSpecialAbility, Resources, Team,
};
use crate::localization;
use crate::ui::audio::translate_audio_event;
use game_engine::common::ascii_string::AsciiString;
use generals_sim::object::group_movement::{self, GroupMovementFacts};
use glam::Vec3 as LogicCoord3D;
use glam::Vec3;
use log::{debug, warn};
use std::collections::{HashMap, HashSet};

impl<'a> CommandExecutor<'a> {
    // === Movement Commands ===
    /// C++ `STD_WAYPOINT_CLAMP_MARGIN` (`AIGroup.cpp:1494`) = 4 * PATHFIND_CELL_SIZE_F.
    const STD_WAYPOINT_CLAMP_MARGIN: f32 = 4.0 * crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL;
    /// C++ `STD_AIRCRAFT_EXTRA_MARGIN` (`AIGroup.cpp:1495`) = 10 * PATHFIND_CELL_SIZE_F.
    const STD_AIRCRAFT_EXTRA_MARGIN: f32 = 10.0 * crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL;

    /// C++ `GeometryInfo::getBoundingCircleRadius` from authored collision geom,
    /// not the pick/click `selection_radius` (`AIGroup.cpp:1790-1791`).
    fn bounding_circle_radius(unit: &crate::game_logic::object::Object) -> f32 {
        let g = &unit.thing().geometry;
        let half_x = ((g.bounds_max.x - g.bounds_min.x).abs() * 0.5).max(0.0);
        let half_z = ((g.bounds_max.z - g.bounds_min.z).abs() * 0.5).max(0.0);
        let authored_shape = half_x > 1e-3 && half_z > 1e-3 && (half_x - half_z).abs() > 1e-3;
        if authored_shape {
            return (half_x * half_x + half_z * half_z).sqrt();
        }
        let radius = g.radius.max(half_x).max(half_z);
        // Unauthored template geometry is the C++ ctor placeholder
        // (GEOMETRY_SPHERE,1,1,1): it carries no real footprint, so derive
        // the scatter/clamp circle from the pick `selection_radius` like
        // Object::construct does for other unauthored-size consumers.
        if !(*unit.geometry_info()).authored && g.radius <= 1.0 + f32::EPSILON {
            unit.selection_radius.max(radius).max(1.0)
        } else {
            radius.max(1.0)
        }
    }

    /// Normalize one host object into the sim-owned group movement fact plane.
    /// Object access, kind resolution, authored-geometry fallback, and the
    /// ground-movement query stay host-side; all planning arithmetic consumes
    /// these facts without touching the object store.
    pub(super) fn group_movement_fact(
        &self,
        obj: &crate::game_logic::object::Object,
    ) -> GroupMovementFacts {
        GroupMovementFacts {
            id: obj.id,
            position: obj.get_position(),
            bounding_radius: Self::bounding_circle_radius(obj),
            formation_id: obj.formation_id,
            formation_offset: obj.formation_offset,
            alive: obj.is_alive(),
            held_or_contained: obj.status.disabled_held || obj.contained_by.is_some(),
            disabled_held: obj.status.disabled_held,
            immobile: obj.is_kind_of(crate::game_logic::KindOf::Immobile),
            structure: obj.is_kind_of(crate::game_logic::KindOf::Structure),
            has_ai: obj.is_mobile() || obj.can_attack(),
            can_move: obj.can_move(),
            infantry: obj.is_kind_of(crate::game_logic::KindOf::Infantry),
            vehicle: obj.is_kind_of(crate::game_logic::KindOf::Vehicle)
                && !obj.is_kind_of(crate::game_logic::KindOf::Aircraft),
            aircraft: obj.is_kind_of(crate::game_logic::KindOf::Aircraft),
            airborne_target: obj.status.airborne_target,
            produced_at_helipad: Self::is_produced_at_helipad(obj),
            mob_nexus: obj.is_kind_of(crate::game_logic::KindOf::MobNexus),
            doing_ground_movement:
                crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(obj),
            cliff_jumper: obj.is_kind_of(crate::game_logic::KindOf::CliffJumper),
            max_speed: obj.movement.max_speed.max(0.0),
            effective_max_speed: obj.effective_max_speed().max(0.0),
            movement_penalty_or_worse: matches!(
                obj.body_damage_state,
                generals_sim::object::BodyDamageType::ReallyDamaged
                    | generals_sim::object::BodyDamageType::Rubble
            ),
            move_priority: obj.selected_locomotor_definition.map(|loco| loco.move_priority),
        }
    }

    pub(super) fn group_movement_facts(&self, units: &[ObjectId]) -> Vec<GroupMovementFacts> {
        units
            .iter()
            .filter_map(|&id| self.game_logic.host_object(id))
            .map(|obj| self.group_movement_fact(obj))
            .collect()
    }

    /// C++ AIGroup tighten/scatter/move-bbox filter (`AIGroup.cpp:1625-1635`,
    /// `:1763`, `:1861`): DISABLED_HELD, KINDOF_IMMOBILE, or no AI. Stun /
    /// subdue / deploy must still count and still receive the order.
    fn group_ai_member_receives_move(unit: &crate::game_logic::object::Object) -> bool {
        if !unit.is_alive() {
            return false;
        }
        if unit.status.disabled_held || unit.contained_by.is_some() {
            return false;
        }
        if unit.is_kind_of(crate::game_logic::KindOf::Immobile)
            || unit.is_kind_of(crate::game_logic::KindOf::Structure)
        {
            return false;
        }
        unit.is_mobile() || unit.can_attack()
    }

    /// C++/leftover still queue the AI move when `can_move` is false (stun).
    fn queue_group_move_goal(&mut self, unit_id: ObjectId, dest: Vec3) -> bool {
        // C++ groupScatter issues the move through the AI interface; the
        // authority call itself handles stun (order queued) and path-failure
        // (set_destination inside unit_command_move_to_moving). A missing or
        // dead object is a plain failure — no direct host-object writes here.
        self.game_logic.unit_command_move_to_moving(unit_id, dest)
    }

    /// C++ `theUnit->setFormationID(NO_FORMATION_ID)` in the free-move loop.
    fn dissolve_free_move_formation_stamps(&mut self, unit_ids: &[ObjectId]) {
        for &unit_id in unit_ids {
            let _ = self
                .game_logic
                .unit_command_set_formation(unit_id, 0, glam::Vec2::ZERO);
        }
    }



    /// C++ `KINDOF_PRODUCED_AT_HELIPAD` — authored KindOf bit (hq-mzd8i).
    fn is_produced_at_helipad(unit: &crate::game_logic::object::Object) -> bool {
        unit.is_kind_of(crate::game_logic::KindOf::ProducedAtHelipad)
    }

    /// C++ `getHelicopterOffset` (`AIGroup.cpp:1799-1826`). Ground plane is XZ.
    fn helicopter_offset(pos: Vec3, idx: i32) -> Vec3 {
        if idx <= 0 {
            return pos;
        }
        const CIRCLE: f32 = 2.0 * std::f32::consts::PI;
        const HELI_DIAMETER: f32 = 70.0;
        let mut radius = HELI_DIAMETER;
        let mut circumference = radius * CIRCLE;
        let mut angle = 0.0f32;
        let mut angle_between = HELI_DIAMETER / circumference * CIRCLE;
        let mut h = 1;
        while h < idx {
            angle += angle_between;
            if angle > CIRCLE {
                radius += HELI_DIAMETER;
                circumference = radius * CIRCLE;
                angle_between = HELI_DIAMETER / circumference * CIRCLE;
                angle -= CIRCLE;
            }
            h += 1;
        }
        Vec3::new(
            pos.x + angle.sin() * radius,
            pos.y,
            pos.z + angle.cos() * radius,
        )
    }

    /// Host adapter for sim-owned waypoint clamping (`AIGroup.cpp:1497-1521`,
    /// `:1569-1593`). The sim owns margins and arithmetic; this host supplies
    /// normalized member facts and world bounds, and keeps height resampling
    /// outside the decision path.
    fn clamp_group_waypoint(&self, units: &[ObjectId], pos: Vec3) -> Vec3 {
        let facts = self.group_movement_facts(units);
        let (world_min, world_max) = self.game_logic.world_bounds();
        group_movement::clamp_group_waypoint_position(pos, &facts, world_min, world_max)
    }

    pub(crate) fn execute_move(
        &mut self,
        units: &[ObjectId],
        destination: Vec3,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        self.execute_group_move_to_position(units, destination, true)
    }

    /// ScriptActions::doMoveToWaypoint calls AIGroup::groupMoveToPosition
    /// with CMD_FROM_SCRIPT. Reuse the group planner while suppressing player
    /// gather, source clipping, voice and stealth-mood effects.
    pub(crate) fn execute_script_team_move(
        &mut self,
        units: &[ObjectId],
        destination: Vec3,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        self.execute_group_move_to_position(units, destination, false)
    }

    fn execute_group_move_to_position(
        &mut self,
        units: &[ObjectId],
        destination: Vec3,
        from_player: bool,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        // Wave 232: move last-writes via GameLogic unit_command_move_free.
        // C++ AIGroup::groupMoveToPosition (AIGroup.cpp:1559-1615): click-to-gather
        // only when !isFormation. A stamped formation always takes
        // friend_moveFormationToPos and is never tightened.
        // C++ clamps the click to map extent before tighten/formation (`:1592-1593`).
        let destination = self.clamp_group_waypoint(units, destination);
        let is_formation = self.group_is_stamped_formation(units);
        if from_player && !is_formation && self.should_tighten_group_move(units, destination) {
            return Ok(self.execute_tighten_to_position(units, destination));
        }
        if is_formation && units.len() > 1 {
            let result = if from_player {
                self.execute_move_formation_to_position(units, destination)?
            } else {
                self.execute_script_formation_move(units, destination)
            };

            return Ok(result);
        }
        self.apply_group_desired_speed(units, false);
        // Enhanced crowd move: build/reuse ONE shared flow field for the
        // whole group order, then either translate rigidly (classic local
        // goals) or fall back to cost-based minimum-crossing slot assignment
        // when rigid translation gives up on a longer/obstructed move.
        let mut crowd_flow_goal_cell: Option<(i32, i32)> = None;
        let translated = if from_player && units.len() > 1 && self.game_logic.motion_rules.enhanced() {
            let facts = self.group_movement_facts(units);
            let ground_layer = generals_sim::pathfinding::PathfindLayerEnum::Ground as u8;
            let all_on_ground_layer = facts.iter().all(|m| {
                self.game_logic
                    .host_object(m.id)
                    .is_some_and(|unit| unit.pathfind_layer == ground_layer)
            });
            if !all_on_ground_layer {
                None
            } else {
                let first_surfaces = facts.iter().find_map(|m| {
                    self.game_logic.host_object(m.id).map(|unit| {
                        if unit.locomotor_surfaces == 0 {
                            generals_sim::pathfinding::SURFACE_GROUND
                        } else {
                            unit.locomotor_surfaces
                        }
                    })
                });
                let surfaces = first_surfaces.unwrap_or(generals_sim::pathfinding::SURFACE_GROUND);
                let (mut bmin, mut bmax) = (destination, destination);
                for m in &facts {
                    bmin = bmin.min(m.position);
                    bmax = bmax.max(m.position);
                }
                let flow = self.game_logic.pathfinding_system.get_or_build_crowd_flow(
                    destination, bmin, bmax, surfaces, false,
                );
                crowd_flow_goal_cell = Some(flow.goal_cell);
                let rigid = {
                    let grid = &self.game_logic.pathfinding_system.grid;
                    group_movement::local_group_goals(&facts, destination, |id, from, to| {
                        let Some(unit) = self.game_logic.host_object(id) else { return false };
                        let cell = grid.world_to_grid(to);
                        let surfaces = if unit.locomotor_surfaces == 0 {
                            generals_sim::pathfinding::SURFACE_GROUND
                        } else {
                            unit.locomotor_surfaces
                        };
                        grid.is_valid_pos(cell)
                            && grid.cell_passable_for(cell, surfaces, false)
                            && grid.solid_contact(from, to, false).is_none()
                    })
                };
                match rigid {
                    Some(goals) => Some(goals),
                    None => {
                        // Rigid translation gave up: assign passable,
                        // non-overlapping formation slots minimizing crossing
                        // with flow-aware travel costs.
                        let center = facts.iter().fold(glam::Vec3::ZERO, |acc, m| acc + m.position)
                            / facts.len().max(1) as f32;
                        let flat = glam::Vec2::new(destination.x - center.x, destination.z - center.z);
                        let approach_dir = if flat.length_squared() > 1e-4 {
                            flat.normalize()
                        } else {
                            glam::Vec2::Y
                        };
                        let request = group_movement::FormationSlotRequest {
                            members: &facts,
                            destination,
                            approach_dir,
                        };
                        let flow_cost = std::sync::Arc::clone(&flow);
                        let grid = &self.game_logic.pathfinding_system.grid;
                        let assigned = group_movement::assign_formation_slots_by_cost(
                            &request,
                            move |from, to| {
                                let euclid = {
                                    let dx = from.x - to.x;
                                    let dz = from.z - to.z;
                                    (dx * dx + dz * dz).sqrt()
                                };
                                let fa = flow_cost.sample_cost_world(glam::Vec2::new(from.x, from.z));
                                let fb = flow_cost.sample_cost_world(glam::Vec2::new(to.x, to.z));
                                match (fa, fb) {
                                    (Some(a), Some(b)) => Some(euclid.max((a - b).abs())),
                                    _ => Some(euclid),
                                }
                            },
                            |pos, radius| {
                                let cell = grid.world_to_grid(pos);
                                if !grid.is_valid_pos(cell)
                                    || !grid.cell_passable_for(cell, surfaces, false)
                                {
                                    return false;
                                }
                                // Larger units probe the ring around the slot
                                // cell so wide hulls never overlap walls.
                                if radius > grid.grid_size() * 0.5 {
                                    for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                                        let n = crate::game_logic::pathfinding::GridPos {
                                            x: cell.x + dx,
                                            y: cell.y + dy,
                                        };
                                        if grid.is_valid_pos(n)
                                            && !grid.cell_passable_for(n, surfaces, false)
                                        {
                                            return false;
                                        }
                                    }
                                }
                                true
                            },
                        );
                        Some(assigned)
                    }
                }
            }
        } else {
            None
        };
        let keep_spacing = translated.is_some();
        let goals = translated.unwrap_or_else(|| self.group_move_destinations(units, destination));
        // C++ free-move loop: setFormationID(NO_FORMATION_ID) (AIGroup.cpp:1681).
        let free_ids: Vec<ObjectId> = goals.iter().map(|(id, _)| *id).collect();
        self.dissolve_free_move_formation_stamps(&free_ids);
        if !keep_spacing && units.len() > 1 && self.compute_ground_path_should_group(units, destination) {
            let assigned_shared_path = if from_player {
                self.game_logic
                    .assign_shared_group_paths(&goals, destination)
            } else {
                self.game_logic
                    .assign_shared_group_paths_for_script(&goals, destination)
            };
            if assigned_shared_path {
                let moved: Vec<ObjectId> = goals.iter().map(|(id, _)| *id).collect();
                let column_config = self.game_logic.group_column_config();
                let inf_columned = {
                    let n = goals
                        .iter()
                        .filter(|(id, _)| {
                            self.game_logic.host_object(*id).is_some_and(|o| {
                                o.is_kind_of(crate::game_logic::KindOf::Infantry)
                                    && !o.is_kind_of(crate::game_logic::KindOf::MobNexus)
                                    && !o.status.disabled_held
                                    && (o.is_mobile() || o.can_attack())
                            })
                        })
                        .count() as i32;
                    let mob = goals.iter().any(|(id, _)| {
                        self.game_logic
                            .host_object(*id)
                            .is_some_and(|o| o.is_kind_of(crate::game_logic::KindOf::MobNexus))
                    });
                    !mob && n >= column_config.min_infantry_for_group
                };
                let veh_columned = {
                    let n = goals.iter().filter(|(id, _)| {
                        self.game_logic.host_object(*id).is_some_and(|o| {
                            o.is_kind_of(crate::game_logic::KindOf::Vehicle)
                                && crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(o)
                                && !o.status.disabled_held
                                && (o.is_mobile() || o.can_attack())
                        })
                    }).count() as i32;
                    n >= column_config.min_vehicles_for_group
                };
                for (unit_id, goal) in &goals {
                    let skip = self.game_logic.host_object(*unit_id).is_some_and(|o| {
                        o.is_kind_of(crate::game_logic::KindOf::Immobile)
                            || o.status.disabled_held
                            || !(o.is_mobile() || o.can_attack())
                            || (inf_columned && o.is_kind_of(crate::game_logic::KindOf::Infantry))
                            || (veh_columned
                                && o.is_kind_of(crate::game_logic::KindOf::Vehicle)
                                && crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(o)
                                && !o.is_kind_of(crate::game_logic::KindOf::CliffJumper))
                            || {
                                let aircraft = o.is_kind_of(crate::game_logic::KindOf::Aircraft)
                                    || o.object_type == crate::game_logic::ObjectType::Aircraft;
                                o.is_kind_of(crate::game_logic::KindOf::Vehicle)
                                    && aircraft
                                    && !crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(o)
                            }
                    });
                    if skip {
                        continue;
                    }
                    let issued = if from_player {
                        self.game_logic
                            .unit_command_move_free(*unit_id, *goal, destination)
                    } else {
                        self.game_logic.unit_command_script_move_to(*unit_id, *goal)
                    };
                    if issued {
                        if let (Some(cell), Some(unit)) = (
                            crowd_flow_goal_cell,
                            self.game_logic.host_objects_mut().get_mut(unit_id),
                        ) {
                            unit.crowd_flow_goal = Some(cell);
                        }
                    }
                }
                if from_player {
                    self.apply_player_stealth_mood_delay(&moved);
                }
                return Ok(CommandResult::Success);
            }
        }
        let mut moved: Vec<ObjectId> = Vec::new();
        let mut missing = false;
        for &(unit_id, goal) in &goals {
            if self
                .game_logic
                .host_object(unit_id)
                .is_some_and(|o| !Self::group_ai_member_receives_move(o))
            {
                continue;
            }
            let moved_ok = if from_player {
                self.game_logic
                    .unit_command_move_free(unit_id, goal, destination)
            } else {
                self.game_logic.unit_command_script_move_to(unit_id, goal)
            };
            if !moved_ok {
                if self.game_logic.host_object(unit_id).is_none() {
                    missing = true;
                }
                continue;
            }
            if let (Some(cell), Some(unit)) = (
                crowd_flow_goal_cell,
                self.game_logic.host_objects_mut().get_mut(&unit_id),
            ) {
                unit.crowd_flow_goal = Some(cell);
            }
            moved.push(unit_id);
            debug!("Unit {} moving to {:?}", unit_id.0, goal);
        }
        if moved.is_empty() && missing {
            return Ok(CommandResult::InvalidTarget);
        }
        if moved.is_empty() && !goals.is_empty() {
            return Ok(CommandResult::InvalidCommand);
        }
        if from_player {
            self.apply_player_stealth_mood_delay(&moved);
        }
        Ok(CommandResult::Success)
    }

    fn execute_script_formation_move(
        &mut self,
        units: &[ObjectId],
        destination: Vec3,
    ) -> CommandResult {
        // C++ AIMoveToState::onEnter uses AIGroup::getSpeed when the existing
        // formation IDs survive the order. This remains an approximation of
        // C++ current-locomotor-speed and damage-penalty filtering.
        self.apply_group_desired_speed(units, true);
        let mut move_destination = destination;
        let mut goals = self.group_move_destinations(units, move_destination);
        if goals.len() > 1 && self.compute_ground_path_should_group(units, destination) {
            match self
                .game_logic
                .assign_shared_formation_paths_for_script(&goals, destination)
            {
                Ok(()) => return CommandResult::Success,
                Err(fallback_destination) => {
                    // C++ friend_moveFormationToPos retains the snapped
                    // m_groundPath endpoint when its trimmed window is empty.
                    move_destination = fallback_destination;
                    goals = self.group_move_destinations(units, move_destination);
                }
            }
        }
        let mut any = false;
        for (id, goal) in goals {
            if self.game_logic.host_object(id).is_some_and(|object| {
                object.status.disabled_held || !(object.is_mobile() || object.can_attack())
            }) {
                continue;
            }
            any |= self.game_logic.unit_command_script_move_to(id, goal);
        }
        if any {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }

    pub(super) fn execute_move_to(
        &mut self,
        units: &[ObjectId],
        destination: Vec3,
        waypoints: &[Vec3],
    ) -> CommandResult {
        self.execute_move_to_orders(units, destination, waypoints)
    }

    /// C++ CommandXlat.cpp:1921-1937 MSG_DO_SALVAGE mimics MSG_DO_MOVETO,
    /// then pickAndPlay replaces VoiceMove with VoiceSalvage when valid
    /// (`CommandXlat.cpp:423-431`, skip=true).
    pub(super) fn execute_salvage(
        &mut self,
        units: &[ObjectId],
        destination: Vec3,
    ) -> CommandResult {
        // VoiceSalvage/VoiceMove is input-translation feedback
        // (`CommandXlat.cpp:423-443`); admission emits it.
        self.execute_move_to_orders(units, destination, &[])
    }

    fn execute_move_to_orders(
        &mut self,
        units: &[ObjectId],
        destination: Vec3,
        waypoints: &[Vec3],
    ) -> CommandResult {
        // Wave 232: move last-writes via GameLogic unit_command_move_to_waypoints.
        let destination = self.clamp_group_waypoint(units, destination);
        if waypoints.is_empty() && self.should_tighten_group_move(units, destination) {
            return self.execute_tighten_to_position(units, destination);
        }
        self.apply_group_desired_speed(units, self.group_is_stamped_formation(units));
        let goals = self.group_move_destinations(units, destination);
        if !self.group_is_stamped_formation(units) {
            let free_ids: Vec<ObjectId> = goals.iter().map(|(id, _)| *id).collect();
            self.dissolve_free_move_formation_stamps(&free_ids);
        }
        let mut moved: Vec<ObjectId> = Vec::new();
        for (unit_id, goal) in goals {
            let goal = self
                .game_logic
                .adjust_group_member_goal(unit_id, goal, destination);
            if self
                .game_logic
                .unit_command_move_to_waypoints(unit_id, goal, waypoints)
            {
                moved.push(unit_id);
            }
        }
        if moved.is_empty() {
            return CommandResult::InvalidCommand;
        }
        self.apply_player_stealth_mood_delay(&moved);

        CommandResult::Success
    }


    /// C++ AIGroup::groupMoveToPosition / computeIndividualDestination residual.
    ///
    /// Sort movers near→far to the click, take the nearest unit as the free-move
    /// "center", then offset each unit's goal by its (clamped) vector from that
    /// center — preserves relative formation instead of inventing a ring.

    /// C++ AIGroup player move/stop stealth residual: delay mood auto-acquire until
    /// unstealthed combat stealth units can cloak again.
    pub(super) fn apply_player_stealth_mood_delay(&mut self, unit_ids: &[ObjectId]) {
        // C++ AIGroup.cpp:1711-1714/2057-2060: each eligible unit consumes one
        // shared logic-stream draw GameLogicRandomValue(0, LOGICFRAMES_PER_SECOND)
        // in selection order; the authority call schedules each member's
        // next_mood_check_time = now + stealth_delay_frames + random_frames.
        let now = self.game_logic.get_frame();
        for &unit_id in unit_ids.iter() {
            let scheduled = self
                .game_logic
                .unit_command_apply_stealth_mood_delay(unit_id, now);
            debug!(
                "stealth mood delay unit={} scheduled_next_mood_check_time={}",
                unit_id.0, scheduled
            );
        }
    }

    pub(crate) fn group_move_destinations(
        &self,
        units: &[ObjectId],
        destination: Vec3,
    ) -> Vec<(ObjectId, Vec3)> {
        let facts = self.group_movement_facts(units);
        let config = self.game_logic.group_column_config();
        group_movement::plan_group_move_destinations_with_config(&facts, destination, config)
    }

    /// Host adapter for sim formation admission (`AIGroup.cpp:1543`,
    /// `:1575-1586`).
    fn group_is_stamped_formation(&self, units: &[ObjectId]) -> bool {
        let facts = self.group_movement_facts(units);
        group_movement::evaluate_stamped_formation(&facts)
    }

    /// Host adapter for sim add-waypoint destination planning
    /// (`AIGroup.cpp:1544-1553`, `:1674-1694`).
    fn group_add_waypoint_destinations(
        &self,
        units: &[ObjectId],
        destination: Vec3,
    ) -> Vec<(ObjectId, Vec3)> {
        let facts = self.group_movement_facts(units);
        group_movement::plan_add_waypoint_destinations(&facts, destination)
    }

    /// Host adapter for sim gather-target admission (`AIGroup.cpp:1559-1608`).
    pub(crate) fn should_tighten_group_move(&self, units: &[ObjectId], destination: Vec3) -> bool {
        if units.len() < 2 {
            return false;
        }
        let facts = self.group_movement_facts(units);
        group_movement::evaluate_group_gather_move(&facts, destination)
    }

    /// Host execution for sim-planned `groupTightenToPosition`
    /// (`AIGroup.cpp:1842-1904`). Ordering and helicopter slot assignment are
    /// sim decisions; command admission and post-command pathfinder position
    /// updates remain host effects in the same visitation order.
    pub(crate) fn execute_tighten_to_position(
        &mut self,
        units: &[ObjectId],
        destination: Vec3,
    ) -> CommandResult {
        // C++ GameLogicDispatch releases temporary weapon locks for the whole
        // selected group before groupMoveToPosition can route into tighten.
        for &unit_id in units {
            self.game_logic.unit_command_release_weapon_lock(
                unit_id,
                crate::game_logic::WeaponLockType::LockedTemporarily,
            );
        }
        if !destination.x.is_finite() || !destination.z.is_finite() {
            return CommandResult::InvalidLocation;
        }
        let facts = self.group_movement_facts(units);
        let goals = group_movement::plan_tighten_destinations(&facts, destination);
        let mut any = false;
        for &(unit_id, dest) in &goals {
            if self.game_logic.unit_command_tighten_to(unit_id, dest)
                || self.queue_group_move_goal(unit_id, dest)
            {
                any = true;
            }
        }
        for &(unit_id, _) in &goals {
            self.game_logic.update_owned_pathfinder_position(unit_id);
        }
        if any {
            self.apply_player_stealth_mood_delay(units);
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }

    /// C++ AIGroup::groupFollowWaypointPath / Exact / AsTeam residual.
    pub(crate) fn execute_follow_waypoint_path(
        &mut self,
        units: &[ObjectId],
        waypoints: &[Vec3],
        exact: bool,
        as_team: bool,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        // `exact` → assign_unit_path_exact (C++ AIFollowWaypointPathExactState).
        if waypoints.is_empty() {
            return Ok(CommandResult::InvalidLocation);
        }
        for wp in waypoints {
            if !wp.x.is_finite() || !wp.z.is_finite() {
                return Ok(CommandResult::InvalidLocation);
            }
        }

        // Membership, center-relative/formation offsets, and near-to-far
        // visitation order are sim-owned decisions. Command admission and
        // path installation remain host execution effects.
        let facts = self.group_movement_facts(units);
        let movers = group_movement::plan_follow_waypoint_offsets(&facts, waypoints[0], as_team);
        if movers.is_empty() {
            return Ok(CommandResult::InvalidCommand);
        }
        self.apply_group_desired_speed(units, as_team);

        let mut any = false;
        for (unit_id, offset) in movers {
            if self.game_logic.unit_refuses_ai_orders(unit_id) {
                continue;
            }

            let unit_wps: Vec<Vec3> = waypoints
                .iter()
                .map(|wp| Vec3::new(wp.x + offset.x, wp.y, wp.z + offset.y))
                .collect();
            let goal = *unit_wps.last().unwrap();
            let via = &unit_wps[..unit_wps.len().saturating_sub(1)];

            let adjusts = self.game_logic.note_move_to_request_path(unit_id);
            let _ = self
                .game_logic
                .unit_command_waypoint_path_prep(unit_id, as_team);
            let ok = if exact {
                self.game_logic.assign_unit_path_exact(unit_id, goal, via)
            } else {
                self.game_logic.assign_unit_path(unit_id, goal, via)
            };
            if ok && adjusts {
                self.game_logic.register_path_goal(unit_id, goal);
            }
            if ok {
                any = true;
            } else if self.path_to_goal_with_state(unit_id, goal, AIState::Moving)? {
                any = true;
            }
        }
        Ok(if any {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        })
    }

    // Column packing, march-priority assignment, lane even-out, stagger, and
    // depth arithmetic are owned by `generals_sim::object::group_movement`.

    /// C++ AIGroup::groupAttackMoveToPosition residual.
    /// ableToAttack → attack-move path + maxShots; else plain move.
    pub(crate) fn execute_attack_move(
        &mut self,
        units: &[ObjectId],
        destination: Vec3,
        max_shots: i32,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        // Wave 232: attack-move last-writes via GameLogic unit_command_attack_move_to_ex.
        // C++ AIGroup::groupAttackMoveToPosition (`AIGroup.cpp:2260-2273`):
        // every member gets the identical `pos` — no column/formation spread.
        if !destination.x.is_finite() || !destination.z.is_finite() {
            return Ok(CommandResult::InvalidLocation);
        }
        // C++ groupAttackMoveToPosition (`AIGroup.cpp:2260-2273`) does NOT
        // clamp the group waypoint — per-player clipping happens later in
        // `setGoalPositionClipped` (`clip_player_goal`).
        // C++ GameLogicDispatch.cpp:750-760 (MSG_DO_ATTACKMOVETO):
        // releaseWeaponLockForGroup(LOCKED_TEMPORARILY) on every
        // movement-family command, for the whole selected group.
        for &unit_id in units {
            self.game_logic.unit_command_release_weapon_lock(
                unit_id,
                crate::game_logic::WeaponLockType::LockedTemporarily,
            );
        }
        let mut any = false;
        for &unit_id in units {
            if self
                .game_logic
                .host_object(unit_id)
                .is_some_and(|u| u.forbid_player_commands)
            {
                continue;
            }

            // C++ groupAttackMoveToPosition: any AI member. No can_move gate —
            // deployed artillery / turret structures still get attack-move.
            let Some(unit) = self.game_logic.host_object(unit_id) else {
                continue;
            };
            let can_attack = unit.can_attack() || unit.weapon.is_some();
            if !(unit.is_mobile() || unit.can_attack() || can_attack) {
                continue;
            }
            if can_attack {
                if self
                    .game_logic
                    .unit_command_attack_move_to_ex_with_effects(
                        unit_id,
                        destination,
                        max_shots,
                        &mut self.ui,
                    )?
                {
                    any = true;
                }
            } else if self
                .game_logic
                .unit_command_move_free(unit_id, destination, destination)
            {
                any = true;
            }
        }
        Ok(if any {
            // VoiceMove is input-translation feedback
            // (`CommandXlat.cpp:858-890`); admission emits it.
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        })
    }

    pub(super) fn execute_force_move(
        &mut self,
        units: &[ObjectId],
        destination: Vec3,
    ) -> CommandResult {
        // C++ GameLogicDispatch.cpp:764-772: force-move routes through the
        // SAME `groupMoveToPosition(dest, false, CMD_FROM_PLAYER)` as move —
        // group waypoint clamp, click-to-gather tighten, and formation-aware
        // planning all apply identically (`AIGroup.cpp:1528-1605`).
        let destination = self.clamp_group_waypoint(units, destination);
        // C++ tests the gather rect only when `!isFormation`
        // (`AIGroup.cpp:1559`): a stamped formation force-move takes the
        // formation path even when the click lands inside the group rect.
        if !self.group_is_stamped_formation(units) && self.should_tighten_group_move(units, destination) {
            return self.execute_tighten_to_position(units, destination);
        }
        self.apply_group_desired_speed(units, self.group_is_stamped_formation(units));
        let goals = self.group_move_destinations(units, destination);
        if !self.group_is_stamped_formation(units) {
            let free_ids: Vec<ObjectId> = goals.iter().map(|(id, _)| *id).collect();
            self.dissolve_free_move_formation_stamps(&free_ids);
        }
        let mut moved: Vec<ObjectId> = Vec::new();
        for (unit_id, goal) in goals {
            let goal = self
                .game_logic
                .adjust_group_member_goal(unit_id, goal, destination);
            if self.game_logic.unit_command_force_move_to(unit_id, goal) {
                moved.push(unit_id);
            }
        }
        if moved.is_empty() {
            return CommandResult::InvalidCommand;
        }
        self.apply_player_stealth_mood_delay(&moved);
        // VoiceCrush/VoiceMove is input-translation feedback
        // (`CommandXlat.cpp:413-421`); admission emits it.
        CommandResult::Success
    }

    pub(crate) fn execute_add_waypoint(
        &mut self,
        units: &[ObjectId],
        destination: Vec3,
    ) -> CommandResult {
        // C++ groupMoveToPosition(addWaypoint=true): clamp first, then
        // isFormation=false / skip column packing / clear formation /
        // computeIndividualDestination. Held/immobile/no-AI members are
        // skipped; the rest still append (AIGroup.cpp:1528-1727).
        // issueMoveToLocationCommand plays VoiceMove for MSG_ADD_WAYPOINT
        // too, but pickAndPlay skips units already moving in waypoint mode.
        let destination = self.clamp_group_waypoint(units, destination);
        // C++ GameLogicDispatch.cpp:795-804 (MSG_ADD_WAYPOINT):
        // releaseWeaponLockForGroup(LOCKED_TEMPORARILY) on every
        // movement-family command, for the whole selected group.
        for &unit_id in units {
            self.game_logic.unit_command_release_weapon_lock(
                unit_id,
                crate::game_logic::WeaponLockType::LockedTemporarily,
            );
        }
        let goals = self.group_add_waypoint_destinations(units, destination);
        let mut moved: Vec<ObjectId> = Vec::new();

        for (unit_id, goal) in goals {
            if self.game_logic.host_object(unit_id).is_none() {
                continue;
            }
            let goal = self
                .game_logic
                .adjust_group_member_goal(unit_id, goal, destination);
            let _ = self
                .game_logic
                .unit_command_set_formation(unit_id, 0, glam::Vec2::ZERO);
            if self.game_logic.unit_refuses_ai_orders(unit_id) {
                continue;
            }
            let accepted = if self.game_logic.uses_selected_ground_follow_path(unit_id) {
                self.game_logic
                    .append_selected_ground_follow_path(unit_id, goal)
                    .unwrap_or_else(|error| {
                        log::error!("Selected FollowPath admission failed: {error}");
                        false
                    })
            } else {
                self.game_logic.append_unit_waypoint(unit_id, goal)
            };
            if !accepted {
                continue;
            }

            moved.push(unit_id);
            debug!("Added waypoint for unit {} at {:?}", unit_id.0, goal);
        }
        self.apply_player_stealth_mood_delay(&moved);

        CommandResult::Success
    }

    /// C++ AIGroup::friend_moveFormationToPos residual.
    /// Paths each formation member to dest + stamped offset.
    pub(crate) fn execute_move_formation_to_position(
        &mut self,
        units: &[ObjectId],
        destination: Vec3,
    ) -> generals_sim::GameLogicResult<CommandResult> {
        // Wave 232: formation move via unit_command_force_move_to.
        if !destination.x.is_finite() || !destination.z.is_finite() {
            return Ok(CommandResult::InvalidLocation);
        }
        // Ensure formation stamps exist.
        let need_stamp = {
            let fid0 = units
                .first()
                .and_then(|id| self.game_logic.host_object(*id))
                .map(|o| o.formation_id)
                .unwrap_or(0);
            fid0 == 0
                || !units.iter().all(|&id| {
                    self.game_logic
                        .host_object(id)
                        .map(|o| o.formation_id == fid0 && fid0 != 0)
                        .unwrap_or(false)
                })
        };
        if need_stamp {
            let _ = self.execute_create_formation(units);
        }
        self.apply_group_desired_speed(units, true);
        let goals = self.group_move_destinations(units, destination);
        let mut any = false;
        for (unit_id, goal) in goals {
            if self.game_logic.host_object(unit_id).is_some_and(|o| {
                o.status.disabled_held
                    || !(o.is_mobile() || o.can_attack())
                    || o.refuses_ai_orders()
            }) {
                continue;
            }
            // C++ aiMoveToPosition to the unit's own position succeeds as a
            // no-op: a stamped offset that reconstructs the current spot
            // (group already in formation at the click) must count as
            // success, not fail the whole formation order.
            let pos = self
                .game_logic
                .host_object(unit_id)
                .map(|o| o.get_position());
            let already_there = pos.is_some_and(|p| (p.x - goal.x).hypot(p.z - goal.z) < 0.1);
            if already_there {
                // C++ still records m_goalPosition for a same-position move
                // (AIUpdateInterface::doCommandMove), so arrival-gated reads
                // observe the formation goal even though no path is walked.
                let _ = self.game_logic.host_object_mut(unit_id);
                if let Some(unit) = self.game_logic.objects.get_mut(&unit_id) {
                    unit.movement.target_position = Some(goal);
                    unit.set_ai_state(
                        AIState::Moving,
                        self.game_logic.frame,
                        &mut crate::game_logic::ObjectAudio::queue(
                            &mut self.game_logic.queued_audio_events,
                        ),
                    );
                }
                any = true;
                continue;
            }
            if self.game_logic.unit_command_force_move_to(unit_id, goal)
                || self.path_to_goal_with_state(unit_id, goal, AIState::Moving)?
            {
                any = true;
            }
        }
        Ok(if any {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        })
    }

    /// C++ AIGroup::groupFollowPath residual (empty body in retail) —
    /// host uses non-exact waypoint follow.
    pub(crate) fn execute_follow_path(
        &mut self,
        units: &[ObjectId],
        path: &[Vec3],
    ) -> generals_sim::GameLogicResult<CommandResult> {
        self.execute_follow_waypoint_path(units, path, false, false)
    }

    pub(crate) fn execute_patrol(&mut self, units: &[ObjectId]) -> CommandResult {
        // Wave 232: patrol last-writes via GameLogic unit_command_patrol.
        let mut any = false;
        for &unit_id in units {
            if self
                .game_logic
                .host_object(unit_id)
                .is_some_and(|u| u.forbid_player_commands)
            {
                continue;
            }
            if self.game_logic.unit_command_patrol(unit_id) {
                any = true;
            }
        }

        if any {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }

    pub(crate) fn execute_scatter(&mut self, units: &[ObjectId]) -> CommandResult {
        // C++ groupScatter far-to-near ordering, center nudging, direction
        // normalization, and four-radius push are sim decisions
        // (`AIGroup.cpp:1736-1785`); host only admits each move command.
        let facts = self.group_movement_facts(units);
        let Some(goals) = group_movement::plan_scatter_destinations(&facts) else {
            return CommandResult::InvalidCommand;
        };
        let mut any = false;
        for (unit_id, dest) in goals {
            if self.queue_group_move_goal(unit_id, dest) {
                any = true;
            }
        }
        if any {
            CommandResult::Success
        } else {
            CommandResult::InvalidCommand
        }
    }
}

#[cfg(test)]
mod column_pack_tests {
    use super::*;

    type Mover = GroupMovementFacts;

    fn mover(id: u32, x: f32, z: f32) -> Mover {
        GroupMovementFacts {
            id: ObjectId(id),
            position: Vec3::new(x, 0.0, z),
            bounding_radius: 10.0,
            formation_id: 0,
            formation_offset: glam::Vec2::ZERO,
            alive: true,
            held_or_contained: false,
            disabled_held: false,
            immobile: false,
            structure: false,
            has_ai: true,
            can_move: true,
            infantry: true,
            vehicle: false,
            aircraft: false,
            airborne_target: false,
            produced_at_helipad: false,
            mob_nexus: false,
            doing_ground_movement: true,
            cliff_jumper: false,
            max_speed: 20.0,
            effective_max_speed: 20.0,
            movement_penalty_or_worse: false,
            move_priority: None,
        }
    }

    /// center=(0,0), destination=(0,500) → dir=(0,1), n=(-1,0), so the lane
    /// lives on the X axis. Infantry destination width = 2.2 cells = 22.
    fn lane_of(goal: Vec3, destination: Vec3) -> i32 {
        let lat = goal.x - destination.x;
        -(lat / 22.0).round() as i32
    }

    /// C++ AIGroup.cpp:805-811: `fiveColumnDelta = 2 - curIndex/((n+3)/5)`
    /// spreads groups of 16+ infantry over five destination columns.
    #[test]
    fn sixteen_unit_column_pack_uses_five_columns() {
        let destination = Vec3::new(0.0, 0.0, 500.0);
        let movers: Vec<Mover> = (0..16_u32)
            .map(|i| mover(i + 1, (i as f32 - 7.5) * 12.0, 0.0))
            .collect();
        let packed = group_movement::plan_column_kind(&movers, destination, 3, 3, 100.0)
            .expect("16 infantry must column-pack");
        assert_eq!(packed.len(), 16);
        let lanes: HashSet<i32> = packed
            .iter()
            .map(|(_, g)| lane_of(*g, destination))
            .collect();
        assert_eq!(
            lanes,
            HashSet::from([-2, -1, 0, 1, 2]),
            "16 units must spread over five columns, goals={packed:?}"
        );
        // C++ even-out: no column holds more than ceil(16/5) = 4 units.
        let mut counts: HashMap<i32, u32> = HashMap::new();
        for (_, g) in &packed {
            *counts.entry(lane_of(*g, destination)).or_insert(0) += 1;
        }
        assert!(
            counts.values().all(|&c| c <= 4),
            "columns must stay balanced, counts={counts:?}"
        );
    }

    /// C++ AIGroup.cpp:819-827 / :838-895: locomotor move priority orders
    /// lane assignment FRONT → MIDDLE → BACK, and the destination depth
    /// (:979-985) trails MIDDLE one cell and BACK two cells behind FRONT.
    /// The shipped host priority proxy is march-speed tertiles.
    #[test]
    fn locomotor_priority_orders_column_depth() {
        let destination = Vec3::new(0.0, 0.0, 500.0);
        let movers: Vec<Mover> = (0..9_u32)
            .map(|i| {
                let mut m = mover(i + 1, (i as f32 - 4.0) * 12.0, 0.0);
                m.max_speed = if i < 3 {
                    30.0
                } else if i < 6 {
                    20.0
                } else {
                    10.0
                };
                m
            })
            .collect();
        let packed = group_movement::plan_column_kind(&movers, destination, 3, 3, 100.0)
            .expect("9 infantry must column-pack");

        // Depth along the march direction (dir = +Z): rank stacks back from
        // the destination, priority adds one cell per band behind FRONT.
        let mean_depth = |ids: &[u32]| -> f32 {
            ids.iter()
                .map(|id| {
                    packed
                        .iter()
                        .find(|(oid, _)| oid.0 == *id)
                        .map(|(_, g)| destination.z - g.z)
                        .unwrap_or(0.0)
                })
                .sum::<f32>()
                / ids.len() as f32
        };
        let front = mean_depth(&[1, 2, 3]);
        let middle = mean_depth(&[4, 5, 6]);
        let back = mean_depth(&[7, 8, 9]);
        assert!(
            middle - front >= 9.5,
            "MIDDLE must trail FRONT by at least the one-cell priority depth, depths=({front},{middle},{back})"
        );
        assert!(
            back - middle >= 9.5,
            "BACK must trail MIDDLE by at least the one-cell priority depth, depths=({front},{middle},{back})"
        );
        assert!(
            middle - front <= 55.0 && back - middle <= 55.0,
            "band gaps must stay in column scale, depths=({front},{middle},{back})"
        );
    }
}
