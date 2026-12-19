//! Host tick `impl GameLogic` — `movement` locomotor pass and path helpers.
//!
//! The driving GameLogic owns movement and path delivery. Presentation only
//! observes the completed pose; it does not select or step another world.
#![allow(unused_imports, non_snake_case)]
use super::super::*;
use crate::game_logic::host_artillery_barrage_flight::HostArtilleryBarrageFlightData;
use generals_sim::object::locomotor::FinalPosition;
use generals_sim::pathfinding::PathfindLayerEnum;

// Borrow only the terrain inputs for the duration of each sample.
// Movement callbacks can replace the actor or change the terrain.
fn movement_terrain<'a>(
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
mod repath;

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

/// C++ ANGLE minSpeed delegates to this same position kernel. These are
/// original operation locals, never a temporary canonical AI target/path.
#[derive(Clone, Copy)]
struct AnglePositionGoal {
    position: Vec3,
    speed: f32,
}
/// Skip `Object::set_locomotor_physics_options` when none of the three fields
/// it can write would change (bitwise for floats, avoiding `-0.0`/`NaN` drift).
#[inline]
fn sync_locomotor_physics_options(obj: &mut Object) {
    let (extra_2d_friction, apply_airborne_friction) = match obj.locomotor_definition() {
        Some(definition) => (
            definition.extra_2d_friction,
            definition.apply_2d_friction_when_airborne,
        ),
        None => (0.0, false),
    };
    let expected_extra =
        generals_sim::physics_motion::PhysicsMotionState::locomotor_extra_friction(
            extra_2d_friction,
            obj.ultra_accurate,
        );
    if !matches!(obj.loco_appearance, LocomotorAppearance::Other)
        && obj.physics_motion.apply_friction_2d_when_airborne == apply_airborne_friction
        && obj.physics_motion.extra_friction.to_bits() == expected_extra.to_bits()
    {
        return;
    }
    obj.set_locomotor_physics_options();
}

impl GameLogic {
    fn sample_locomotor_march_inputs(
        &self,
        id: ObjectId,
        obj: &Object,
        enhanced: bool,
    ) -> Option<(f32, f32, f32, generals_sim::pathfinding::PathfindCellType, bool, f32, bool)> {
        if obj.is_kind_of(KindOf::Immobile)
            || obj
                .artillery_barrage_transport
                .as_ref()
                .is_some_and(HostArtilleryBarrageFlightData::uses_wing_physics)
            || self.authored_paradrop_owns_motion(id, obj)
        {
            return None;
        }
        let pos = obj.get_position();
        let smooth = matches!(
            obj.loco_behavior_z,
            LocomotorBehaviorZ::SmoothRelativeToHighestLayer
        );
        let (gy, sy, underwater) = if smooth {
            let ground = movement_terrain(
                &self.world_services,
                &self.pathfinding_system.grid,
                self.terrain.as_ref(),
            )
            .raw_ground(pos, obj.ground_height);
            (ground, ground, self.is_underwater_at(pos))
        } else {
            let (land, surface, underwater) = self.terrain_surface_and_underwater_at(pos);
            let ground = land.unwrap_or(obj.ground_height);
            (ground, surface.unwrap_or(ground), underwater)
        };
        let sy = if matches!(
            obj.loco_behavior_z,
            LocomotorBehaviorZ::RelativeToGroundAndBuildings
        ) {
            self.ground_or_structure_height_at(pos, gy)
        } else if smooth {
            movement_terrain(
                &self.world_services,
                &self.pathfinding_system.grid,
                self.terrain.as_ref(),
            )
            .highest_surface(obj)
        } else {
            sy
        };
        let ahead_y = if matches!(obj.loco_appearance, LocomotorAppearance::Climber) {
            if let Some(tgt) = obj.movement.target_position {
                let dx = tgt.x - pos.x;
                let dz = tgt.z - pos.z;
                let dlen = (dx * dx + dz * dz).sqrt();
                let ahead = if dlen > 0.001 {
                    Vec3::new(pos.x + dx / dlen, pos.y, pos.z + dz / dlen)
                } else {
                    pos
                };
                self.terrain_height_at(ahead).unwrap_or(pos.y)
            } else {
                pos.y
            }
        } else {
            pos.y
        };
        let layer = obj.pathfind_layer;
        let cell_type = self.pathfinding_system.grid.locomotor_cell_type(pos, layer);
        // C++ Locomotor.cpp:1000-1003. DECK_HEIGHT_OFFSET lowers the
        // airborne sample by the producer's landing deck before both tests.
        let deck_drop = if obj.core.object_status_bits != 0
            && obj.producer_id.is_some()
            && obj.has_object_status_bit("DECK_HEIGHT_OFFSET")
        {
            obj.producer_id
                .and_then(|pid| self.objects.get(&pid))
                .and_then(|producer| {
                    producer
                        .thing()
                        .template
                        .parking_place
                        .as_ref()
                        .map(|pp| pp.landing_deck_height_offset)
                })
                .unwrap_or(0.0)
        } else {
            0.0
        };
        // A nested aim/fire state can outlive its victim or precede
        // pursuit by a tick. Only suspend a real route for a viable
        // shot. Use the attack machine's slot, leech and sight rules.
        let planted = enhanced
            && obj.is_kind_of(KindOf::Infantry)
            && obj.status.attacking
            && (obj.status.moving
                || obj.movement.target_position.is_some()
                || !obj.movement.path.is_empty())
            && matches!(obj.ai_state(), AIState::AttackMoving | AIState::Attacking)
            && matches!(
                obj.attack_substate(),
                AttackSubState::AimAtTarget | AttackSubState::FireWeapon
            )
            && !obj.has_temporary_ai_move()
            && !obj.is_significantly_above_terrain()
            && obj.target.is_some_and(|target| {
                self.objects
                    .get(&target)
                    .is_some_and(|victim| victim.is_alive())
                    && !self.out_of_weapon_range_object(id, target)
            });
        Some((gy, sy, ahead_y, cell_type, underwater, deck_drop, planted))
    }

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
        let mut travel_pass = super::motion_sweep::TravelPass::default();
        let pose_frame = self.frame;
        let enhanced = self.motion_rules.enhanced();
        self.refresh_movement_routes(object_ids);
        travel_pass.lanes = super::street_traffic::TrafficFrame::capture(self);

        let order = super::motion_sweep::TravelPass::traffic_order(self, object_ids, |id| *id);
        for &id in order {
            let mut outcome = MarchOutcome::default();
            let Some((ground_y, surface_y, climber_ahead_y, cell_type, underwater, deck_drop, planted)) =
                (if let Some(obj) = self.objects.get(&id) {
                    if obj.transport_movement().state.is_some() {
                        self.prepare_transport_return_path(id);
                        let Some(obj) = self.objects.get(&id) else {
                            continue;
                        };
                        self.sample_locomotor_march_inputs(id, obj, enhanced)
                    } else {
                        self.sample_locomotor_march_inputs(id, obj, enhanced)
                    }
                } else {
                    continue;
                })
            else {
                continue;
            };
            let mut restamp_after_move = false;
            'unit: {
                if let Some(mut obj) = self.objects.get_mut(&id) {
                    obj.physics_motion.clear_frame_landing_splat();
                    if obj.is_disabled() {
                        if obj.status.disabled_freefall {
                            // Release both the object and borrowed terrain view before original Body callbacks.
                            let _ = obj;
                            self.drive_owned_contact_with_effects(
                                id,
                                crate::game_logic::object::StampContact::Start(ground_y),
                                Object::step_stamp_contact_with_effects,
                                effects,
                            )?;
                        } else {
                            obj.movement.velocity = Vec3::ZERO;
                        }
                        break 'unit;
                    }
                    // C++ Locomotor.cpp:954-958 getIsStunned — no motive walk.
                    // Leave velocity for PhysicsBehavior tumble / shock tick.
                    if obj.is_shock_stunned() {
                        // Release both the object and borrowed terrain view before original Body callbacks.
                        let _ = obj;
                        self.drive_owned_contact_with_effects(
                            id,
                            crate::game_logic::object::StampContact::Start(ground_y),
                            Object::step_stamp_contact_with_effects,
                            effects,
                        )?;
                        break 'unit;
                    }
                    // C++ locoUpdate_moveTowardsPosition always applyMotiveForce(0)
                    // so collide/friction treat the unit as driven (Locomotor.cpp:1010-1014).
                    let mut angle_position_goal = None;
                    if obj.locomotor_goal_type == LocoGoalType::Angle {
                        obj.choose_good_locomotor_from_current_set(
                            cell_type,
                            self.locomotor_definitions.receiving(),
                        );
                        obj.tick_do_locomotor_blocked_frames();
                        // C++ doLocomotor still advances blocked bookkeeping
                        // when chooseGoodLocomotorFromCurrentSet leaves no
                        // current member, but member physics and movement are
                        // inside `if (m_curLocomotor)`.
                        if obj.selected_locomotor_definition.is_none() {
                            break 'unit;
                        }
                        sync_locomotor_physics_options(obj);
                        obj.final_position.cancel();
                        obj.maintain_pos_valid = false;
                        if obj.min_speed > 0.0 {
                            // getMinSpeed is source dist/frame. Main's admitted
                            // minimum is units/sec; convert only this source local.
                            let distance = 2.0 * (obj.min_speed / 30.0);
                            let angle = obj.locomotor_goal_angle;
                            let position = obj.get_position()
                                + Vec3::new(angle.cos() * distance, 0.0, -angle.sin() * distance);
                            angle_position_goal = Some(AnglePositionGoal {
                                position,
                                speed: obj.min_speed,
                            });
                            obj.set_face_loco_frame(self.frame);
                        } else {
                            let pos = obj.get_position();
                            let angle = obj.locomotor_goal_angle;
                            let goal =
                                pos + Vec3::new(angle.cos() * 1000.0, 0.0, -angle.sin() * 1000.0);
                            // Source rotateTowardsPosition uses full maxTurnRate,
                            // not moveTowardsPositionWheels' speed turn factor.
                            let max_turn = obj.effective_turn_rate() * dt;
                            let _ = obj;
                            if self
                                .rotate_owned_pivot_with_effects(
                                    id, goal, max_turn, pose_frame, effects,
                                )
                                .is_none()
                            {
                                break 'unit;
                            }
                            obj = match self.objects.get_mut(&id) {
                                Some(object) => object,
                                None => break 'unit,
                            };
                            obj.set_face_loco_frame(self.frame);
                            // Leftover unused `handle_behavior_z_for` via leftover
                            // `get_surface_ht_at_pt`. Single Z — never pose-Y then double.
                            let sy = if matches!(
                                obj.loco_behavior_z,
                                LocomotorBehaviorZ::SmoothRelativeToHighestLayer
                            ) {
                                movement_terrain(
                                    &self.world_services,
                                    &self.pathfinding_system.grid,
                                    self.terrain.as_ref(),
                                )
                                .highest_surface(obj)
                            } else {
                                surface_y
                            };
                            let face_goal_y = obj.get_position().y;
                            let z_goal = Some(face_goal_y);
                            let _ = obj;
                            if !self.apply_owned_locomotor_z_with_effects(
                                id, z_goal, pose_frame, effects,
                            )? {
                                break 'unit;
                            }
                            obj = match self.objects.get_mut(&id) {
                                Some(object) => object,
                                None => break 'unit,
                            };
                            obj.stamp_airborne_target_from_locomotor();
                            if obj.num_frames_blocked > 1 {
                                obj.num_frames_blocked = 1;
                            }
                            obj.cur_max_blocked_speed = 999_999.0;
                            break 'unit;
                        }
                    }

                    if planted {
                        obj.movement.velocity.x = 0.;
                        obj.movement.velocity.z = 0.;
                        obj.invalidate_velocity_magnitude();
                        obj.set_status_moving(false);
                        break 'unit;
                    }

                    let has_move_goal = angle_position_goal.is_some()
                        || obj.movement.target_position.is_some()
                        || !obj.movement.path.is_empty();
                    // C++ POSITION/ANGLE goals clear m_doFinalPosition.
                    // NONE is the only case that may keep the slide.
                    if has_move_goal && obj.locomotor_goal_type != LocoGoalType::None {
                        obj.final_position.cancel();
                    }
                    let skip_loco_move = angle_position_goal.is_none()
                        && obj.waiting_for_path
                        && obj.movement.path.is_empty()
                        && obj.locomotor_goal_type == LocoGoalType::PositionOnPath;
                    // Restore the movement bit for the retained march. Both
                    // the path follower and the animation bank consume it.
                    if enhanced
                        && has_move_goal && !skip_loco_move && !obj.status.moving
                        && obj.is_kind_of(KindOf::Infantry)
                        && matches!(obj.ai_state(), AIState::AttackMoving | AIState::Moving)
                    {
                        obj.set_status_moving(true);
                    }
                    // C++ Locomotor.cpp:1055 — treatAsAirborne skips appearance
                    // 2D motive only. handleBehaviorZ, IS_BRAKING, braking cheat,
                    // path advance, hover OVER_WATER, and arrival still run
                    // (hq-hq4t8).
                    let allow_2d_motive = obj.allows_airborne_motive_force()
                        || !obj
                            .height_treats_as_airborne(obj.get_position().y - ground_y - deck_drop);
                    if obj.is_rappelling() {
                        // C++ AIRappelState owns Z; handleBehaviorZ must not snap to Y=0.
                        // Release both the object and borrowed terrain view before original Body callbacks.
                        let _ = obj;
                        self.drive_owned_contact_with_effects(
                            id,
                            crate::game_logic::object::StampContact::Start(ground_y),
                            Object::step_stamp_contact_with_effects,
                            effects,
                        )?;
                        break 'unit;
                    }

                    // C++ doLocomotor: chooseGoodLocomotorFromCurrentSet then blocked bookkeeping.
                    if angle_position_goal.is_none() {
                        obj.choose_good_locomotor_from_current_set(
                            cell_type,
                            self.locomotor_definitions.receiving(),
                        );
                        obj.tick_do_locomotor_blocked_frames();
                        // Match AIUpdateInterface::doLocomotor: selection and
                        // blocked bookkeeping precede a nullable member gate;
                        // setPhysicsOptions and the remainder require a loco.
                        if obj.selected_locomotor_definition.is_none() {
                            break 'unit;
                        }
                        sync_locomotor_physics_options(obj);
                    }
                    obj.is_blocked = false;
                    if obj.waiting_for_path
                        && obj.movement.path.is_empty()
                        && obj.locomotor_goal_type == LocoGoalType::PositionOnPath
                    {
                        // C++ returns UPDATE_SLEEP_FOREVER before the airborne
                        // stamp and the blocked-speed reset (AIUpdate.cpp:2161).
                        break 'unit;
                    }
                    // AIUpdate.cpp:2185-2189 projects the raw/optimized path
                    // once, then updates the layer before the locomotor runs.
                    let mut ground_path_lead = None;
                    let mut ground_progress = None;
                    if angle_position_goal.is_none()
                        && !obj.host_skip_dead_locomotor()
                        && obj.locomotor_goal_type == LocoGoalType::PositionOnPath
                        && !obj.movement.path.is_empty()
                        && crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(obj)
                    {
                        let _ = obj;
                        let (lead, layer) = {
                            let objects = self
                                .objects
                                .read()
                                .with_players(&self.players)
                                .with_team_factory(&self.team_factory);
                            let Some(mover) = objects.lookup(&id) else {
                                break 'unit;
                            };
                            let surfaces = if mover.locomotor_surfaces != 0 {
                                mover.locomotor_surfaces
                            } else {
                                generals_sim::pathfinding::SURFACE_GROUND
                            };
                            // Use the same forward-only cursor for steering and
                            // waypoint consumption, including optimized links.
                            let movement = &mover.movement;
                            let start = if self.motion_rules.enhanced() {
                                let cursor = generals_sim::object::path_progression::ground_progress(
                                    &movement.path, movement.path_cursor, mover.get_position(),
                                );
                                ground_progress = Some(cursor);
                                movement.path.cursor_ordinal(&cursor).saturating_sub(1)
                            } else {
                                0
                            };
                            let (lead, _, requested) =
                                crate::game_logic::PathfindingSystem::compute_point_on_route_for(
                                    mover.get_position(),
                                    &mover.movement.path,
                                    start,
                                    Some(&self.pathfinding_system.grid),
                                    surfaces,
                                    mover.crusher_level > 0,
                                    mover.ignored_obstacle_id.map(|obstacle| obstacle.0),
                                    Some(crate::game_logic::pathfinding::LineReceiver {
                                        mover,
                                        objects,
                                    }),
                                    self.motion_rules,
                                );
                            let layer = requested.map(|requested| {
                                if requested == 1
                                    || self
                                        .pathfinding_system
                                        .grid
                                        .object_interacts_with_bridge_layer(
                                            mover.get_position(),
                                            mover.geometry_info().minor_radius,
                                            mover.pathfind_layer,
                                            requested,
                                        )
                                {
                                    requested
                                } else {
                                    1
                                }
                            });
                            (lead, layer)
                        };
                        ground_path_lead = Some(lead);
                        if let Some(layer) = layer {
                            self.set_owned_pathfinder_layer(id, layer);
                        }
                        obj = match self.objects.get_mut(&id) {
                            Some(object) => object,
                            None => break 'unit,
                        };
                    }
                    outcome.blocked = angle_position_goal.is_none() && obj.num_frames_blocked > 0;
                    if has_move_goal && !skip_loco_move {
                        obj.apply_motive_force(glam::Vec3::ZERO, self.frame);
                    }
                    let here = obj.get_position();
                    let cell = self.pathfinding_system.grid.world_to_grid(here);
                    let unpinched_cliff = cell_type
                        == generals_sim::pathfinding::PathfindCellType::Cliff
                        && !self.pathfinding_system.grid.is_pinched(cell);
                    let in_move = obj.status.moving || has_move_goal;
                    if in_move && unpinched_cliff {
                        let climb = 1u128
                            << crate::game_logic::host_enum_table_residual::climbing_model_bit();
                        let rappel = 1u128
                            << crate::game_logic::host_enum_table_residual::rappelling_model_bit();
                        if obj.moving_backwards {
                            obj.model_condition_bits &= !climb;
                        } else {
                            obj.model_condition_bits &= !rappel;
                        }
                    }
                    if obj.num_frames_blocked > 7 {
                        // > 1/4 s blocked clears MODELCONDITION_MOVING only.
                        obj.clear_moving_model_bits();
                    } else if in_move {
                        obj.stamp_internal_move_cliff_model(unpinched_cliff);
                    }
                    if in_move
                        && !obj.movement.path.is_empty()
                        && obj.locomotor_goal_type != LocoGoalType::PositionExplicit
                        && obj.locomotor_goal_type != LocoGoalType::Angle
                    {
                        obj.set_locomotor_goal_position_on_path();
                    }
                    obj.apply_hover_over_water(underwater);
                    // C++ locoUpdate_moveTowardsPosition:968-977 — non-air invalid
                    // terrain runs fixInvalidPosition and returns (no 2D motive).
                    if has_move_goal && !skip_loco_move {
                        let surfaces = if obj.locomotor_surfaces != 0 {
                            obj.locomotor_surfaces
                        } else {
                            generals_sim::pathfinding::SURFACE_GROUND
                        };
                        let air = (surfaces & generals_sim::pathfinding::SURFACE_AIR) != 0;
                        if !air && !obj.allow_invalid_position {
                            let pos = obj.get_position();
                            if !valid_movement_terrain_at(
                                &self.pathfinding_system.grid,
                                surfaces,
                                pos,
                                obj.pathfind_layer,
                            ) && try_fix_invalid_position_3x3(
                                obj,
                                &self.pathfinding_system.grid,
                                surfaces,
                                self.frame,
                            ) {
                                let z_goal = None;
                                let _ = obj;
                                if !self.apply_owned_locomotor_z_with_effects(
                                    id, z_goal, pose_frame, effects,
                                )? {
                                    break 'unit;
                                }
                                obj = match self.objects.get_mut(&id) {
                                    Some(object) => object,
                                    None => break 'unit,
                                };
                                // Release both the object and borrowed terrain view before original Body callbacks.
                                let _ = obj;
                                self.drive_owned_contact_with_effects(
                                    id,
                                    crate::game_logic::object::StampContact::Start(ground_y),
                                    Object::step_stamp_contact_with_effects,
                                    effects,
                                )?;
                                let Some(mut obj) = self.objects.get_mut(&id) else {
                                    break 'unit;
                                };
                                if !outcome.blocked && obj.num_frames_blocked > 1 {
                                    obj.num_frames_blocked = 1;
                                }
                                obj.cur_max_blocked_speed = 999_999.0;
                                break 'unit;
                            }
                        }
                    }
                    if obj.host_skip_dead_locomotor() {
                        if !outcome.blocked && obj.num_frames_blocked > 1 {
                            obj.num_frames_blocked = 1;
                        }
                        obj.cur_max_blocked_speed = 999_999.0;
                        let z_goal = None;
                        let _ = obj;
                        if !self
                            .apply_owned_locomotor_z_with_effects(id, z_goal, pose_frame, effects)?
                        {
                            break 'unit;
                        }
                        obj = match self.objects.get_mut(&id) {
                            Some(object) => object,
                            None => break 'unit,
                        };
                        // Release both the object and borrowed terrain view before original Body callbacks.
                        let _ = obj;
                        self.drive_owned_contact_with_effects(
                            id,
                            crate::game_logic::object::StampContact::Start(ground_y),
                            Object::step_stamp_contact_with_effects,
                            effects,
                        )?;
                        break 'unit;
                    }

                    let z_motive = matches!(
                        obj.loco_behavior_z,
                        LocomotorBehaviorZ::SurfaceRelativeHeight
                            | LocomotorBehaviorZ::SmoothRelativeToHighestLayer
                            | LocomotorBehaviorZ::AbsoluteHeight
                            | LocomotorBehaviorZ::FixedSurfaceRelativeHeight
                            | LocomotorBehaviorZ::FixedAbsoluteHeight
                            | LocomotorBehaviorZ::RelativeToGroundAndBuildings
                    ) || matches!(
                        obj.loco_appearance,
                        LocomotorAppearance::Hover | LocomotorAppearance::Wings
                    );
                    // C++ moveTowardsPositionClimb latches FLAG_CLIMBING on real
                    // goal Z (host Y). Flattening that Y made dz==0 so CLIMBER
                    // never slowed or reversed (Locomotor.cpp:1711-1739).
                    let keep_goal_y = z_motive
                        || matches!(obj.loco_appearance, LocomotorAppearance::Climber)
                        || obj.host_uses_close_enough_dist_3d();
                    let close_enough = obj.host_close_enough_dist();

                    // C++ advances the waypoint at most once per frame; the
                    // post-integration advance below is suppressed when the
                    // top-of-loop projection advance already consumed
                    // waypoints.
                    let mut advanced_index_this_frame = false;
                    // C++ moveTowardsPositionLegs compares goalPos.z before the
                    // XZ march flattens it (Locomotor.cpp:1596-1598).
                    let mut raw_goal_y: Option<f32> = None;
                    if angle_position_goal.is_none()
                        && !obj.movement.path.is_empty()
                        && obj.movement.path_cursor.current().is_some()
                    {
                        let current_pos = obj.get_position();
                        // C++ Path::computePointOnPath (AIPathfind.cpp:769-860)
                        // advances the closest segment by forward projection —
                        // the lead points past node[i], so gating the index on
                        // a node radius stalled corner-cutting units in
                        // stop-go loops. Advance while the projection is past
                        // node[i]; arrival is a separate final-goal check.
                        let advanced = ground_progress.unwrap_or_else(|| Self::advance_path_index_by_projection(
                            &obj.movement.path,
                            obj.movement.path_cursor,
                            current_pos,
                        ));
                        if advanced != obj.movement.path_cursor {
                            obj.movement.path_cursor = advanced;
                            obj.refresh_follow_path_extra_distance();
                            advanced_index_this_frame = true;
                        }

                        // Arrival is only the final goal node: locomotor
                        // close-enough distance to the last node, with the C++
                        // ground sanity refusing to plant when 2D to it exceeds
                        // 4*PATHFIND_CELL_SIZE (AIStates.cpp:1887-1904).
                        if !obj.movement.has_next_path_node() {
                            let last = *obj.movement.path.last().unwrap();
                            if generals_sim::object::path_progression::evaluate_final_path_arrival(
                                obj.host_locomotor_distance_to_goal(current_pos, last),
                                close_enough,
                                horiz(current_pos, last),
                                z_motive,
                            ) {
                                obj.movement.path_cursor.advance(&obj.movement.path);
                                advanced_index_this_frame = true;
                                obj.note_waypoint_path_arrival();
                                let transport = obj.transport_movement();
                                let do_evac = transport.pending_evacuate;
                                let and_exit = transport.pending_exit;
                                if obj.needs_internal_move_arrival_observation() {
                                    outcome.plant_goal = obj.movement.path.last().copied();
                                    obj.finish_locomotor_path_leg(
                                        &mut crate::game_logic::ObjectAudio::queue(
                                            &mut self.queued_audio_events,
                                        ),
                                    );
                                    if obj.holds_air_position_when_idle() {
                                        let surface_y = movement_terrain(
                                            &self.world_services,
                                            &self.pathfinding_system.grid,
                                            self.terrain.as_ref(),
                                        )
                                        .surface_at(obj.get_position(), obj.ground_height);
                                        let _ = obj;
                                        if !self.maintain_owned_locomotor_appearance_with_effects(
                                            id, dt, pose_frame, surface_y, &mut travel_pass, effects,
                                        ) {
                                            break 'unit;
                                        }
                                        obj = match self.objects.get_mut(&id) {
                                            Some(object) => object,
                                            None => break 'unit,
                                        };
                                    }
                                } else if obj.holds_air_position_when_idle() {
                                    obj.movement.clear_path();
                                    obj.movement.target_position = None;
                                    obj.maintain_pos_valid = false;
                                    obj.can_path_through_units = false;
                                    obj.ignored_obstacle_id = None;
                                    obj.queue_for_path_frame = 0;
                                    obj.set_precise_z_pos(false);
                                    obj.set_status_moving(false);
                                    if adjusts_destination_now(obj) {
                                        obj.set_locomotor_goal_none();
                                    }
                                    let surface_y = movement_terrain(
                                        &self.world_services,
                                        &self.pathfinding_system.grid,
                                        self.terrain.as_ref(),
                                    )
                                    .surface_at(obj.get_position(), obj.ground_height);
                                    let _ = obj;
                                    if !self.maintain_owned_locomotor_appearance_with_effects(
                                        id, dt, pose_frame, surface_y, &mut travel_pass, effects,
                                    ) {
                                        break 'unit;
                                    }
                                    obj = match self.objects.get_mut(&id) {
                                        Some(object) => object,
                                        None => break 'unit,
                                    };
                                } else {
                                    outcome.plant_goal = obj.movement.path.last().copied();
                                    if matches!(obj.ai_state(), AIState::AttackMoving) {
                                        obj.movement.clear_path();
                                        obj.movement.target_position = None;
                                        let crate_leg = obj.requested_victim_id.is_some_and(|id| {
                                            self.host_money_crates.get(id).is_some()
                                        });
                                        if crate_leg {
                                            obj.requested_victim_id = None;
                                        }
                                        let resume = if crate_leg {
                                            obj.requested_destination
                                        } else {
                                            None
                                        };
                                        if let Some(dest) = resume {
                                            obj.movement.target_position = Some(dest);
                                            obj.set_status_moving(true);
                                        } else {
                                            obj.set_status_moving(false);
                                            if adjusts_destination_now(obj) {
                                                obj.set_locomotor_goal_none();
                                            }
                                        }
                                    } else {
                                        outcome.finish_move(obj, &mut self.queued_audio_events);
                                    }
                                }
                                if do_evac {
                                    obj.unit_ai_runtime.update_transport_movement(|movement| {
                                        movement.pending_evacuate = true;
                                        movement.pending_exit = and_exit;
                                    });
                                }
                                let z_goal = None;
                                let _ = obj;
                                if !self.apply_owned_locomotor_z_with_effects(
                                    id, z_goal, pose_frame, effects,
                                )? {
                                    break 'unit;
                                }
                                obj = match self.objects.get_mut(&id) {
                                    Some(object) => object,
                                    None => break 'unit,
                                };
                                // Release both the object and borrowed terrain view before original Body callbacks.
                                let _ = obj;
                                self.drive_owned_contact_with_effects(
                                    id,
                                    crate::game_logic::object::StampContact::Start(ground_y),
                                    Object::step_stamp_contact_with_effects,
                                    effects,
                                )?;
                                break 'unit;
                            }
                        }

                        // Flight ignores obstacles and heads to the final node.
                        let lead = ground_path_lead
                            .or_else(|| obj.movement.path.last().copied())
                            .unwrap_or(current_pos);
                        let mut target = lead;
                        raw_goal_y = Some(lead.y);
                        // Ground locos keep XZ march; Z-motive / Climber keep lead Y
                        // so preferredHeight can rise and climb can latch on dz.
                        if !keep_goal_y {
                            target.y = current_pos.y;
                        }
                        obj.movement.target_position = Some(target);
                    }

                    if let Some(target_pos) = angle_position_goal
                        .map(|goal| goal.position)
                        .or(obj.movement.target_position)
                    {
                        let goal = MarchGoal {
                            target_pos,
                            angle_position_goal,
                            raw_goal_y,
                            close_enough,
                            z_motive,
                            keep_goal_y,
                            advanced_index_this_frame,
                            allow_2d_motive,
                            ground_y,
                            deck_drop,
                            climber_ahead_y,
                            dt,
                            pose_frame,
                        };
                        if !self.march_toward_goal(
                            id,
                            goal,
                            &mut outcome,
                            &mut travel_pass,
                            effects,
                        )? {
                            break 'unit;
                        }
                        obj = match self.objects.get_mut(&id) {
                            Some(object) => object,
                            None => break 'unit,
                        };
                    } else {
                        let current = obj.get_position();
                        let on_ground = !obj.is_above_terrain()
                            && obj.pathfind_layer == PathfindLayerEnum::Ground as u8;
                        let ground_height = obj.ground_height;
                        let settled = obj.final_position.advance(current, on_ground, |position| {
                            movement_terrain(
                                &self.world_services,
                                &self.pathfinding_system.grid,
                                self.terrain.as_ref(),
                            )
                            .raw_ground(position, ground_height)
                        });
                        if let Some(position) = settled {
                            let _ = obj;
                            let position =
                                self.sweep_locomotor_step(id, position, true, &mut travel_pass);
                            if !self.publish_travel_position(id, position, pose_frame, effects) {
                                break 'unit;
                            }
                            obj = match self.objects.get_mut(&id) {
                                Some(object) => object,
                                None => break 'unit,
                            };
                        }
                        // C++ maintainCurrentPosition: appearance, then one Z update.
                        let surface_y = movement_terrain(
                            &self.world_services,
                            &self.pathfinding_system.grid,
                            self.terrain.as_ref(),
                        )
                        .surface_at(obj.get_position(), obj.ground_height);
                        let _ = obj;
                        if !self.maintain_owned_locomotor_appearance_with_effects(
                            id, dt, pose_frame, surface_y, &mut travel_pass, effects,
                        ) {
                            break 'unit;
                        }
                        obj = match self.objects.get_mut(&id) {
                            Some(object) => object,
                            None => break 'unit,
                        };
                        let sy = if matches!(obj.loco_appearance, LocomotorAppearance::Wings) {
                            if matches!(
                                obj.loco_behavior_z,
                                LocomotorBehaviorZ::SmoothRelativeToHighestLayer
                            ) {
                                movement_terrain(
                                    &self.world_services,
                                    &self.pathfinding_system.grid,
                                    self.terrain.as_ref(),
                                )
                                .highest_surface(obj)
                            } else {
                                surface_y
                            }
                        } else {
                            surface_y
                        };
                        let z_goal = obj.maintain_pos.map(|p| p.y);
                        let _ = obj;
                        if !self
                            .apply_owned_locomotor_z_with_effects(id, z_goal, pose_frame, effects)?
                        {
                            break 'unit;
                        }
                        obj = match self.objects.get_mut(&id) {
                            Some(object) => object,
                            None => break 'unit,
                        };
                    }
                    // C++ AIUpdate.cpp:2270. Clamp from this frame's locomotor
                    // `blocked` local, not the collision flag cleared at :2125.
                    if !outcome.blocked && obj.num_frames_blocked > 1 {
                        obj.num_frames_blocked = 1;
                    }
                    // C++ AIUpdate.cpp:2281. The cap is only for this frame's collision.
                    obj.cur_max_blocked_speed = 999_999.0;
                    restamp_after_move = true;
                }
            }
            self.admit_host_radar_disabled_edges(id);
            if restamp_after_move {
                // C++ PhysicsUpdate.cpp:739-743 samples getLayerHeight on the
                // post-integrate position and adds the carrier deck.
                let sample = self.objects.get(&id).map(|obj| {
                    (
                        obj.get_position(),
                        obj.ground_height,
                        obj.has_object_status_bit("DECK_HEIGHT_OFFSET"),
                        obj.producer_id,
                    )
                });
                if let Some((pos, fallback, deck, producer)) = sample {
                    let mut gy = self.terrain_height_at(pos).unwrap_or(fallback);
                    if deck {
                        if let Some(pid) = producer {
                            if let Some(extra) = self.objects.get(&pid).and_then(|carrier| {
                                carrier
                                    .thing()
                                    .template
                                    .parking_place
                                    .as_ref()
                                    .map(|pp| pp.landing_deck_height_offset)
                            }) {
                                gy += extra;
                            }
                        }
                    }
                    self.drive_owned_contact_with_effects(
                        id,
                        crate::game_logic::object::StampContact::Start(gy),
                        Object::step_stamp_contact_with_effects,
                        effects,
                    )?;
                }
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
        }

        self.drain_pending_transport_exits_with_effects(effects)?;
        Ok(())
    }

    /// Closest-segment projection on the host XZ polyline — the same loop as
    /// `PathfindingSystem::compute_point_on_path_for`
    /// (pathfinding/system_routes.rs; C++ AIPathfind.cpp:769-851). Returns the
    /// closest segment's start-node index and clamped projection parameter so
    /// the waypoint advance and the lead-point computation agree.
    fn closest_segment_projection(
        pos: Vec3,
        path: &crate::game_logic::pathfinding::PathRoute,
        start: Option<usize>,
    ) -> (Option<usize>, f32) {
        generals_sim::object::path_progression::closest_segment_projection(pos, path, start)
    }

    /// C++ tracks the path by closest segment with forward projection
    /// (AIPathfind.cpp:769-860): intermediate nodes have no arrival radius —
    /// only the final goal uses closeEnoughDist (AIStates.cpp:1885-1904).
    fn advance_path_index_by_projection(
        path: &crate::game_logic::pathfinding::PathRoute,
        cursor: crate::game_logic::pathfinding::PathCursor,
        pos: Vec3,
    ) -> crate::game_logic::pathfinding::PathCursor {
        generals_sim::object::path_progression::advance_path_cursor_by_projection(path, cursor, pos)
    }

    /// C++ `applyMotiveForce(0)` at locoUpdate_moveTowardsPosition entry.
    /// Host collide/friction need the motive window even when GW owns pose.
    pub(in super::super) fn arm_march_motive_flags(&mut self, object_ids: &[ObjectId]) {
        for &id in object_ids {
            let Some(mut obj) = self.objects.get_mut(&id) else {
                continue;
            };
            if obj.is_disabled() || obj.host_skip_dead_locomotor() || obj.is_shock_stunned() {
                continue;
            }
            if obj.waiting_for_path {
                continue;
            }
            let has_move_goal =
                obj.movement.target_position.is_some() || !obj.movement.path.is_empty();
            if has_move_goal {
                obj.apply_motive_force(glam::Vec3::ZERO, self.frame);
            }
        }
    }

    /// C++ `AIUpdate.cpp:2276-2279` after movement for the frame.
    pub(in super::super) fn stamp_airborne_targets_from_locomotor(
        &mut self,
        object_ids: &[ObjectId],
    ) {
        self.stamp_airborne_targets_from_locomotor_with_effects(object_ids, &mut Default::default())
            .expect("receiving airborne stamp callback failed")
    }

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
        for (id, obj) in self.objects.registered() {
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

    /// Drain this world's accepted shots into its CombatSystem (fire-spawn authority apply).
    pub(crate) fn drain_pending_projectiles_into_combat(&mut self) {
        self.drain_pending_projectiles_into_combat_with_effects(&mut Default::default())
            .expect("receiving projectile admission failed")
    }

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

    /// Complete projectile contacts without advancing their flight positions.
    pub(crate) fn resolve_projectiles_hits_only(&mut self) -> Vec<ObjectId> {
        self.resolve_projectiles_hits_only_with_effects(&mut Default::default())
            .expect("receiving projectile impact failed")
    }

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
