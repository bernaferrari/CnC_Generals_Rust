//! Host tick `impl GameLogic` — `movement` locomotor pass and path helpers.
//!
//! The driving GameLogic owns movement and path delivery. Presentation only
//! observes the completed pose; it does not select or step another world.
#![allow(unused_imports, non_snake_case)]
use super::super::*;
use generals_sim::object::locomotor::FinalPosition;
use generals_sim::pathfinding::PathfindLayerEnum;

// Borrow only the terrain inputs for the duration of each sample.
// Movement callbacks can replace the actor or change the terrain.
pub(super) fn movement_terrain<'a>(
    services: &'a gamelogic::system::engine_stores::WorldServices,
    grid: &'a crate::game_logic::PathfindingGrid,
    terrain: Option<&'a crate::game_logic::terrain::TerrainData>,
) -> super::flight_terrain::FlightTerrainView<'a> {
    super::flight_terrain::FlightTerrainView {
        grid,
        logical: Some(services.terrain().as_ref()),
        terrain,
    }
}

mod arrival;
mod march;
mod path_goals;
mod preparation;
mod repath;
mod travel;

use super::motion_sweep::TravelPass;

#[derive(Clone, Copy)]
struct MarchTick {
    dt: f32,
    pose_frame: u32,
    enhanced: bool,
}

#[derive(Clone, Copy)]
struct MarchInputs {
    ground_y: f32,
    climber_ahead_y: f32,
    cell_type: generals_sim::pathfinding::PathfindCellType,
    underwater: bool,
    deck_drop: f32,
    planted: bool,
}

/// A projected point and its path cursor always refer to the same leg.
/// Facing at minimum speed has its own temporary goal, outside the path.
enum MarchTarget {
    Angle(AnglePositionGoal),
    Ground(path_goals::GroundLead),
    Direct,
}

/// A route stays valid across terrain and locomotor callbacks only after
/// the controller and the support layer have accepted this tick's inputs.
struct MarchRoute {
    target: MarchTarget,
    allow_2d_motive: bool,
    blocked: bool,
}

#[derive(Default)]
struct MarchOutcome {
    blocked: bool,
    plant_goal: Option<Vec3>,
    enter_idle: bool,
}

impl MarchOutcome {
    fn finish_move(&mut self, obj: &mut Object, audio: &mut crate::game_logic::SessionAudio) {
        obj.can_path_through_units = false;
        obj.set_precise_z_pos(false);
        obj.ignored_obstacle_id = None;
        obj.queue_for_path_frame = 0;
        self.enter_idle |= generals_sim::object::move_completion_enters_idle(
            matches!(obj.ai_state(), AIState::Moving | AIState::AttackMoving),
            obj.has_temporary_ai_move(),
            matches!(
                obj.retained_ai_root_state(),
                AIState::JetReturningForLanding | AIState::JetReturnToDeadAirfield
            ),
        );
        obj.stop_moving(&mut crate::game_logic::ObjectAudio::queue(audio));
        if adjusts_destination_now(obj) {
            obj.set_locomotor_goal_none();
        }
    }
}

// Values observed before the position controller runs. Callbacks can
// change the live pose, but cannot change this tick's original goal.
struct MarchGoal {
    target_pos: Vec3,
    angle_position_goal: Option<AnglePositionGoal>,
    raw_goal_y: Option<f32>,
    close_enough: f32,
    z_motive: bool,
    keep_goal_y: bool,
    advanced_index_this_frame: bool,
    allow_2d_motive: bool,
    ground_y: f32,
    deck_drop: f32,
    climber_ahead_y: f32,
    dt: f32,
    pose_frame: u32,
}

// Grid distance excludes elevation. Vertical motion has its own controller.
fn horiz(a: Vec3, b: Vec3) -> f32 {
    let dx = a.x - b.x;
    let dz = a.z - b.z;
    (dx * dx + dz * dz).sqrt()
}

impl crate::game_logic::elbow_room::ElbowRoom {
    // Scale the ground movement integrator only. Weapon, order and physics
    // timers stay on the simulation clock. A new target cancels the march.
    fn march_scale(&self, unit: &Object) -> f32 {
        use glam::Vec3Swizzles as _;
        if !matches!(
            unit.loco_appearance,
            LocomotorAppearance::LegsTwo
                | LocomotorAppearance::Treads
                | LocomotorAppearance::WheelsFour
                | LocomotorAppearance::Motorcycle
        ) {
            return 1.;
        }
        if self.errand(unit.id).is_some() {
            return 1.5;
        }
        let Some(end) = unit.requested_destination else {
            return 1.;
        };
        if !self.bound_for(unit.id, end.xz()) {
            return 1.;
        }

        let at = unit.get_position();
        // Keep the gap clear between turns of opposing vehicle columns.
        // Queue spacing and swept terrain contacts still limit each step.
        let near_gap = !unit.is_kind_of(KindOf::Infantry)
            && self.gaps.iter().any(|gap| gap.within_approach(at.xz()));
        // Ease back to normal speed for final alignment and braking.
        let (pace, approach) = if near_gap {
            (3.5, 64.)
        } else if self.marching(unit) {
            (3.8, 32.)
        } else {
            (2.2, 64.)
        };
        1. + (pace - 1.) * (horiz(at, end) / approach).min(1.)
    }
}

/// C++ ANGLE minSpeed delegates to this same position kernel. These are
/// original operation locals, never a temporary canonical AI target/path.
#[derive(Clone, Copy)]
struct AnglePositionGoal {
    position: Vec3,
    speed: f32,
}

impl GameLogic {
    // Authored flight controllers own both route selection and movement.
    // Replanning for those units can overwrite a live drop or barrage.
    fn uses_march_controller(&self, id: ObjectId, obj: &Object) -> bool {
        !obj.is_kind_of(KindOf::Immobile)
            && !obj
                .artillery_barrage_transport
                .as_ref()
                .is_some_and(|flight| flight.uses_wing_physics())
            && !self.authored_paradrop_owns_motion(id, obj)
    }

    #[cfg(test)]
    /// C++ doLocomotor pass for every object: repath bookkeeping, then the
    /// per-unit path follow and pose integrate. Body of `update_movement`
    /// after the GameWorld movement-authority early-return (pure code motion;
    /// the authority gate itself lives in `movement.rs`).
    pub(in super::super) fn update_movement_locomotor_pass(
        &mut self,
        object_ids: &[ObjectId],
        dt: f32,
    ) -> generals_sim::GameLogicResult<()> {
        self.update_movement_locomotor_pass_with_effects(object_ids, dt, &mut Default::default())
    }

    pub(in super::super) fn update_movement_locomotor_pass_with_effects(
        &mut self,
        object_ids: &[ObjectId],
        dt: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let mut travel_pass = super::motion_sweep::TravelPass::for_movers(object_ids.len());
        let enhanced = self.motion_rules.enhanced();
        let tick = MarchTick {
            dt,
            pose_frame: self.frame,
            enhanced,
        };
        self.refresh_movement_routes(object_ids);
        self.end_shifts();
        if enhanced
            && object_ids.iter().any(|id| {
                self.objects.get(id).is_some_and(|o| {
                    super::street_traffic::steering_role(o).is_some()
                        && (o.movement.target_position.is_some() || !o.movement.path.is_empty())
                })
            })
        {
            self.leave_factories_behind(object_ids);
            self.cut_corners(object_ids);
            travel_pass.crowd = super::crowd::Crowd::survey(self);
            self.mind_doorways(&mut travel_pass.crowd);
            self.look_ahead(&mut travel_pass.crowd);
        }

        let order = super::motion_sweep::TravelPass::traffic_order(self, object_ids, |id| *id);
        for &id in order {
            let Some(obj) = self.objects.get(&id) else {
                continue;
            };
            if obj.transport_movement().state.is_some() {
                self.prepare_transport_return_path(id);
            }
            let Some(inputs) = self
                .objects
                .get(&id)
                .and_then(|o| self.sample_locomotor_march_inputs(id, o, enhanced))
            else {
                continue;
            };

            let mut outcome = MarchOutcome::default();
            let restamp = if let Some(route) = self.prepare_march(id, tick, inputs, effects)? {
                outcome.blocked = route.blocked;
                self.advance_march(
                    id,
                    tick,
                    inputs,
                    route,
                    &mut outcome,
                    &mut travel_pass,
                    effects,
                )?
            } else {
                false
            };
            self.commit_march(id, outcome, restamp, effects)?;
        }

        self.step_aside(&mut travel_pass.crowd);
        self.drain_pending_transport_exits_with_effects(effects)?;
        Ok(())
    }

    fn stamp_march_contact(
        &mut self,
        id: ObjectId,
        height: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.drive_owned_contact_with_effects(
            id,
            crate::game_logic::object::StampContact::Start(height),
            Object::step_stamp_contact_with_effects,
            effects,
        )?;
        Ok(())
    }

    fn finish_blocked_speed(obj: &mut Object, blocked: bool) {
        if !blocked && obj.num_frames_blocked > 1 {
            obj.num_frames_blocked = 1;
        }
        // A collision caps speed for the current tick only.
        obj.cur_max_blocked_speed = 999_999.0;
    }

    /// Contact callbacks may remove the actor. Observe radar edges before
    /// and after contact and re-read the actor before issuing follow-ups.
    fn commit_march(
        &mut self,
        id: ObjectId,
        outcome: MarchOutcome,
        restamp_after_move: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.admit_host_radar_disabled_edges(id);
        if restamp_after_move && let Some(obj) = self.objects.get(&id) {
            // Sample after travel. The mover may have changed carrier or layer.
            let terrain = self
                .terrain_height_at(obj.get_position())
                .unwrap_or(obj.ground_height);
            let ground = self.physics_ground_y_with_deck(obj, terrain);
            self.stamp_march_contact(id, ground, effects)?;
        }
        self.admit_host_radar_disabled_edges(id);
        if let Some(goal) = outcome.plant_goal {
            if self
                .objects
                .get(&id)
                .is_none_or(|unit| !unit.has_active_selected_follow_path())
            {
                self.apply_arrival_goal_snap(id, Some(goal));
            }
        }
        self.finish_transport_return_phase_with_effects(id, effects)?;
        if outcome.enter_idle
            && let Some(nested) = self
                .objects
                .get(&id)
                .map(|object| object.unit_ai_runtime.parent_state().is_some())
        {
            if nested {
                self.enter_ai_idle_child_owned(id);
            } else {
                self.enter_base_ai_idle_owned(id, effects)?;
            }
        }
        Ok(())
    }

    #[cfg(test)]
    /// C++ `AIUpdate.cpp:2276-2279` after movement for the frame.
    pub(in super::super) fn stamp_airborne_targets_from_locomotor(
        &mut self,
        object_ids: &[ObjectId],
    ) {
        self.stamp_airborne_targets_from_locomotor_with_effects(object_ids, &mut Default::default())
            .expect("receiving airborne stamp callback failed")
    }

    #[cfg(test)]
    pub(in super::super) fn stamp_airborne_targets_from_locomotor_with_effects(
        &mut self,
        object_ids: &[ObjectId],
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        for &id in object_ids {
            let Some((pos, fallback)) = self.objects.get(&id).and_then(|obj| {
                (!(obj.is_disabled() && !obj.status.disabled_freefall))
                    .then_some((obj.get_position(), obj.ground_height))
            }) else {
                continue;
            };
            let ground_y = self.terrain_height_at(pos).unwrap_or(fallback);
            self.drive_owned_contact_with_effects(
                id,
                crate::game_logic::object::StampContact::Start(ground_y),
                Object::step_stamp_contact_with_effects,
                effects,
            )?;
            self.admit_host_radar_disabled_edges(id);
        }
        Ok(())
    }

    #[cfg(test)]
    /// C++ AIExitState::update polls isExitBusy / getAiFreeToExit every frame
    /// with no hull-stop requirement. move-to-and-evacuate still waits for
    /// the first unload at its destination.
    pub(in super::super) fn drain_pending_transport_exits(
        &mut self,
    ) -> generals_sim::GameLogicResult<()> {
        self.drain_pending_transport_exits_with_effects(&mut Default::default())
    }

    pub(in super::super) fn drain_pending_transport_exits_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let mut evac_now: Vec<(ObjectId, bool, bool)> = Vec::new();
        for (id, obj) in self.objects.awake() {
            let transport = obj.transport_movement();
            if !transport.pending_evacuate {
                continue;
            }
            if matches!(
                transport.state,
                Some(generals_sim::object::ai::TransportReturnState::TemporaryMove { .. })
            ) {
                continue;
            }
            // C++ ChinookAIUpdate::isIdle rejects a saved pending command.
            // A takeoff transition may be idle for one callback before replay;
            // generic exit polling must not auto-land it at the old origin.
            if obj
                .chinook_ai
                .as_ref()
                .is_some_and(|ai| ai.pending_command.is_some())
            {
                continue;
            }
            let stopped = obj.movement.path.is_empty() && !obj.status.moving;
            let stream = transport.pending_stream
                && !(obj.transport_delay_exit_in_air() && obj.is_above_terrain_for_exit());
            if stopped || stream {
                evac_now.push((
                    *id,
                    transport.pending_exit,
                    transport.activate_team_on_evacuate,
                ));
            }
        }
        for (id, and_exit, activate_team) in evac_now {
            let evacuated = self.evacuate_container_now_with_effects(id, and_exit, effects);
            if activate_team {
                // AIMoveAndEvacuateState::update activates the team after its
                // aiEvacuate call issues the rider-exit orders; the exits
                // themselves still complete asynchronously.
                self.activate_leftover_team_for_host_object_with_effects(id, effects);
                if let Some(object) = self.objects.get_mut(&id) {
                    object
                        .unit_ai_runtime
                        .update_transport_movement(|movement| {
                            movement.activate_team_on_evacuate = false;
                        });
                }
            }
            evacuated?;
        }
        Ok(())
    }
    /// Update AI behavior for all objects
    /// Enhanced with AI decision system for intelligent behavior

    #[cfg(test)]
    /// Drain this world's accepted shots into its CombatSystem (fire-spawn authority apply).
    pub(crate) fn drain_pending_projectiles_into_combat(&mut self) {
        self.drain_pending_projectiles_into_combat_with_effects(&mut Default::default())
            .expect("receiving projectile admission failed")
    }

    #[cfg(test)]
    pub(crate) fn drain_pending_projectiles_into_combat_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.materialize_owned_queued_projectiles_with_effects(effects)?;
        self.update_projectile_weapon_bonus_upgrades(None);
        self.apply_owned_projectileless_delayed_damage_with_effects(effects)?;
        self.execute_pending_weapon_fire_ocls_with_effects(effects)?;
        Ok(())
    }

    #[cfg(test)]
    /// Complete projectile contacts without advancing their flight positions.
    pub(crate) fn resolve_projectiles_hits_only(&mut self) -> Vec<ObjectId> {
        self.resolve_projectiles_hits_only_with_effects(&mut Default::default())
            .expect("receiving projectile impact failed")
    }

    #[cfg(test)]
    pub(crate) fn resolve_projectiles_hits_only_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Vec<ObjectId>> {
        self.combat_system.refresh_homing_aims(self.objects.read());
        // Use the same installed receiving-owner completion as the ordinary
        // projectile step; zero dt preserves this hit-only admission boundary.
        let hits = self.update_owned_projectile_impacts_with_effects(0.0, effects)?;
        self.flush_projectile_impact_fx_with_effects(effects)?;
        Ok(hits)
    }
}

pub(super) fn adjusts_destination_now(obj: &crate::game_logic::Object) -> bool {
    if obj.is_parachuting() {
        return false;
    }
    let landed_chinook = obj
        .chinook_ai
        .as_ref()
        .is_some_and(|ai| ai.flight_status == generals_sim::chinook::ChinookFlightStatus::Landed);
    !landed_chinook
        && !(obj.chinook_ai.is_some() && obj.allow_invalid_position)
        && obj.adjust_destinations()
}

/// C++ `Pathfinder::validMovementTerrain` (AIPathfind.cpp:4763-4783).
/// Obstacle/Impassable are terrain-present (true). Else locomotor surfaces
/// must intersect the cell's surface mask. Out-of-grid is false (NULL cell).
pub(super) fn valid_movement_terrain_at(
    grid: &crate::game_logic::PathfindingGrid,
    surfaces: u32,
    world_pos: Vec3,
    layer: u8,
) -> bool {
    use crate::game_logic::locomotor_bootstrap::valid_locomotor_surfaces_for_cell_type;
    use generals_sim::pathfinding::PathfindCellType;
    let cell = grid.world_to_grid(world_pos);
    if !grid.is_valid_pos(cell) {
        return false;
    }
    // PathfindLayer::getCell returns NULL for CELL_IMPASSABLE
    // (AIPathfind.cpp:3636-3637); Pathfinder::getCell then uses the ground map.
    // BridgeImpassable stays on the layer and is not the early-true case.
    let ty = grid.locomotor_cell_type(world_pos, layer);
    if matches!(
        ty,
        PathfindCellType::Obstacle | PathfindCellType::Impassable
    ) {
        return true;
    }
    (surfaces & valid_locomotor_surfaces_for_cell_type(ty)) != 0
}

/// C++ `Locomotor::fixInvalidPosition` (Locomotor.cpp:1500-1562).
/// Dozer exempt, 3×3 vote, skip if already leaving (dot > 0.25), extra push
/// when velocity-dot < 0.
fn try_fix_invalid_position_3x3(
    obj: &mut crate::game_logic::Object,
    grid: &crate::game_logic::PathfindingGrid,
    surfaces: u32,
    frame: u32,
) -> bool {
    let layer = obj.pathfind_layer;
    obj.fix_invalid_position_with(frame, |check| {
        valid_movement_terrain_at(grid, surfaces, check, layer)
    })
}

/// Inherit the approach tangent only when a ballistic step clears the next
/// contact. Reject vertical steps (walls) and sub-suspension chatter.
fn crest_velocity(back: f32, here: f32, front: f32, stride: f32, gravity: f32) -> f32 {
    let rise = here - back;
    if rise <= -gravity || rise > stride || front > here || gravity >= 0.0 {
        return 0.0;
    }
    let lift = rise.min(stride * 0.28);
    // Ignore hops whose predicted apex is below half a world unit.
    if lift * lift > -gravity { lift } else { 0.0 }
}

#[test]
fn crest_velocity_requires_speed_and_a_real_ramp() {
    let gravity = -256. / 900.;
    assert_eq!(crest_velocity(5., 5., 0., 4., gravity), 0.);
    assert_eq!(crest_velocity(4.9, 5., 5., 0.4, gravity), 0.);
    assert_eq!(crest_velocity(0., 5., 5., 4., gravity), 0.);
    assert_eq!(crest_velocity(4., 5., 5., 4., gravity), 1.);
}

#[derive(Clone, Copy)]
struct HoverDeparture {
    goal: Vec3,
    speed_fraction: f32,
}

/// Borrow the pending route without consuming it. A smooth ramp from 15%
/// to 85% of the climb keeps the skids clear and leaves speed for ascent.
fn hover_departure(
    obj: &crate::game_logic::Object,
    pos: Vec3,
    ceiling: f32,
    frame: u32,
) -> Option<HoverDeparture> {
    use generals_sim::chinook::{ChinookAiState, ChinookFlightStatus, ChinookPendingCommand};
    if obj.loco_appearance != LocomotorAppearance::Hover
        || obj.locomotor_goal_type != LocoGoalType::PositionExplicit
    {
        return None;
    }
    let ai = obj.chinook_ai.as_ref()?;
    if ai.flight_status != ChinookFlightStatus::TakingOff || ai.preferred_height <= 0. {
        return None;
    }
    let ([x, z, _], cruise_fraction) = match ai.pending_command {
        Some(
            ChinookPendingCommand::MoveTo(dest)
            | ChinookPendingCommand::MoveAndEvacuate { dest, .. },
        ) => (dest, 0.45),
        None if ai.state == ChinookAiState::TakeoffAndExit => (ai.original_pos, 0.45),
        // A transport can lift automatically before its return order
        // arrives. Ease back toward its origin while clearing the drop
        // zone, without issuing a return order or moving an idle hover.
        None if ai.contained_count == 0
            && ai.pad_search_applied
            && obj.frame_exit_not_busy != 0
            && frame.saturating_sub(obj.frame_exit_not_busy) < 3 * generals_sim::time::LOGIC_HZ =>
        {
            (ai.original_pos, 0.16)
        }
        _ => return None,
    };
    let goal = Vec3::new(x, pos.y, z);
    let pad = (ceiling - ai.preferred_height).max(obj.ground_height);
    let progress = (pos.y - pad) / ai.preferred_height;
    if progress <= 0.15
        || goal.distance_squared(pos) <= generals_sim::chinook::ARRIVAL_DISTANCE_SQUARED
    {
        return None;
    }
    let t = ((progress - 0.15) / 0.7).min(1.);
    Some(HoverDeparture {
        goal,
        speed_fraction: cruise_fraction * t * t * (3. - 2. * t),
    })
}
