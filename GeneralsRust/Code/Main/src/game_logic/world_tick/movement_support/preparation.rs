//! Sample the world before movement, handle interruptions and choose a route.
//! Contact, pivot and layer callbacks can remove the mover.

use super::path_goals::GroundLead;
use super::*;
use generals_game_domain::math::PortableMath as _;

fn awaiting_first_node(obj: &Object) -> bool {
    obj.waiting_for_path
        && obj.movement.path.is_empty()
        && obj.locomotor_goal_type == LocoGoalType::PositionOnPath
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
    let expected_extra = generals_sim::physics_motion::PhysicsMotionState::locomotor_extra_friction(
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
    fn climber_ahead_height(&self, obj: &Object, pos: Vec3) -> f32 {
        if !matches!(obj.loco_appearance, LocomotorAppearance::Climber) {
            return pos.y;
        }
        let Some(goal) = obj.movement.target_position else {
            return pos.y;
        };
        let delta = Vec3::new(goal.x - pos.x, 0., goal.z - pos.z);
        let distance = delta.length();
        let ahead = if distance > 0.001 {
            pos + delta / distance
        } else {
            pos
        };
        self.terrain_height_at(ahead).unwrap_or(pos.y)
    }

    pub(super) fn sample_locomotor_march_inputs(
        &self,
        id: ObjectId,
        obj: &Object,
        enhanced: bool,
    ) -> Option<MarchInputs> {
        if !self.uses_march_controller(id, obj) {
            return None;
        }
        let pos = obj.get_position();
        let smooth = matches!(
            obj.loco_behavior_z,
            LocomotorBehaviorZ::SmoothRelativeToHighestLayer
        );
        let (gy, underwater) = if smooth {
            let ground = movement_terrain(
                &self.world_services,
                &self.pathfinding_system.grid,
                self.terrain.as_ref(),
            )
            .raw_ground(pos, obj.ground_height);
            (ground, self.is_underwater_at(pos))
        } else {
            let (land, _, underwater) = self.terrain_surface_and_underwater_at(pos);
            (land.unwrap_or(obj.ground_height), underwater)
        };
        let ahead_y = self.climber_ahead_height(obj, pos);
        let layer = obj.pathfind_layer;
        let cell_type = self.pathfinding_system.grid.locomotor_cell_type(pos, layer);
        let deck_drop = self.movement_deck_offset(obj).unwrap_or(0.);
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
        Some(MarchInputs {
            ground_y: gy,
            climber_ahead_y: ahead_y,
            cell_type,
            underwater,
            deck_drop,
            planted,
        })
    }

    /// Blocked time advances even if the terrain has no usable locomotor.
    fn select_march_locomotor(
        obj: &mut Object,
        cell: generals_sim::pathfinding::PathfindCellType,
        store: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) -> bool {
        obj.choose_good_locomotor_from_current_set(cell, store);
        obj.tick_do_locomotor_blocked_frames();
        if obj.selected_locomotor_definition.is_none() {
            return false;
        }
        sync_locomotor_physics_options(obj);
        true
    }

    /// A stationary pivot consumes the tick. A body with a minimum
    /// speed must fly or drive forward while turning toward the bearing.
    fn face_march_goal(
        &mut self,
        id: ObjectId,
        tick: MarchTick,
        cell: generals_sim::pathfinding::PathfindCellType,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<AnglePositionGoal>> {
        let Some(obj) = self.objects.get_mut(&id) else {
            return Ok(None);
        };
        if !Self::select_march_locomotor(obj, cell, self.locomotor_definitions.receiving()) {
            return Ok(None);
        }
        obj.final_position.cancel();
        obj.maintain_pos_valid = false;
        let angle = obj.locomotor_goal_angle;
        let aim = Vec3::new(angle.p_cos(), 0., -angle.p_sin());
        if obj.min_speed > 0. {
            let step = obj.min_speed / generals_sim::time::LOGIC_FRAMES_PER_SECOND;
            let position = obj.get_position() + aim * (2. * step);
            obj.set_face_loco_frame(self.frame);
            return Ok(Some(AnglePositionGoal {
                position,
                speed: obj.min_speed,
            }));
        }
        let goal = obj.get_position() + aim * 1000.;
        let max_turn = obj.effective_turn_rate() * tick.dt;
        if self
            .rotate_owned_pivot_with_effects(id, goal, max_turn, tick.pose_frame, effects)
            .is_none()
        {
            return Ok(None);
        }
        let Some(obj) = self.objects.get_mut(&id) else {
            return Ok(None);
        };
        obj.set_face_loco_frame(self.frame);
        let height = obj.get_position().y;
        if self.apply_owned_locomotor_z_with_effects(id, Some(height), tick.pose_frame, effects)?
            && let Some(obj) = self.objects.get_mut(&id)
        {
            obj.stamp_airborne_target_from_locomotor();
            Self::finish_blocked_speed(obj, false);
        }
        Ok(None)
    }

    fn stamp_route_model(
        obj: &mut Object,
        grid: &crate::game_logic::PathfindingGrid,
        cell_type: generals_sim::pathfinding::PathfindCellType,
        has_move_goal: bool,
    ) {
        let here = obj.get_position();
        let cell = grid.world_to_grid(here);
        let unpinched_cliff = cell_type == generals_sim::pathfinding::PathfindCellType::Cliff
            && !grid.is_pinched(cell);
        let in_move = obj.status.moving || has_move_goal;
        if in_move && unpinched_cliff {
            let climb = 1u128 << crate::game_logic::host_enum_table_residual::climbing_model_bit();
            let rappel =
                1u128 << crate::game_logic::host_enum_table_residual::rappelling_model_bit();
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
    }

    fn correct_ground_position(
        obj: &mut Object,
        grid: &crate::game_logic::PathfindingGrid,
        frame: u32,
    ) -> bool {
        let surfaces = obj.ground_surfaces();
        surfaces & generals_sim::pathfinding::SURFACE_AIR == 0
            && !obj.allow_invalid_position
            && !valid_movement_terrain_at(grid, surfaces, obj.get_position(), obj.pathfind_layer)
            && try_fix_invalid_position_3x3(obj, grid, surfaces, frame)
    }

    fn march_target(
        &self,
        id: ObjectId,
        enhanced: bool,
        angle: Option<AnglePositionGoal>,
    ) -> Option<MarchTarget> {
        if let Some(goal) = angle {
            return Some(MarchTarget::Angle(goal));
        }
        let obj = self.objects.get(&id)?;
        if obj.locomotor_goal_type != LocoGoalType::PositionOnPath || obj.movement.path.is_empty() {
            return Some(MarchTarget::Direct);
        }
        // Follow actual clearance corners. A projected point beyond a
        // turn can sit across a cliff from the driver.
        if enhanced
            && self.fieldcraft.room.marching(obj)
            && !obj.waiting_for_path
            && obj.movement.path_cursor.previous().is_some()
            && obj
                .movement
                .path
                .nodes()
                .iter()
                .all(|node| node.layer == Some(PathfindLayerEnum::Ground as u8))
        {
            return Some(match obj.movement.current_path_position() {
                Some(point) => MarchTarget::Ground(GroundLead {
                    point,
                    layer: None,
                    progress: Some(obj.movement.path_cursor),
                }),
                None => MarchTarget::Direct,
            });
        }
        if !obj.host_skip_dead_locomotor()
            && crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(obj)
        {
            return self.ground_path_lead(id).map(MarchTarget::Ground);
        }
        Some(MarchTarget::Direct)
    }

    /// Interruptions, pivots, waiting and recovery can consume an entire
    /// tick without advancing a path. They still need the common commit.
    pub(super) fn prepare_march(
        &mut self,
        id: ObjectId,
        tick: MarchTick,
        inputs: MarchInputs,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<MarchRoute>> {
        let MarchInputs {
            ground_y,
            cell_type,
            planted,
            ..
        } = inputs;
        let Some(mut obj) = self.objects.get_mut(&id) else {
            return Ok(None);
        };
        obj.physics_motion.clear_frame_landing_splat();
        if obj.is_disabled() {
            if obj.status.disabled_freefall {
                self.stamp_march_contact(id, ground_y, effects)?;
            } else {
                obj.set_physical_velocity(Vec3::ZERO);
            }
            return Ok(None);
        }
        // C++ Locomotor.cpp:954-958 getIsStunned — no motive walk.
        // Leave velocity for PhysicsBehavior tumble / shock tick.
        if obj.is_shock_stunned() {
            self.stamp_march_contact(id, ground_y, effects)?;
            return Ok(None);
        }
        let angle_position_goal = if obj.locomotor_goal_type == LocoGoalType::Angle {
            let Some(goal) = self.face_march_goal(id, tick, cell_type, effects)? else {
                return Ok(None);
            };
            let Some(live) = self.objects.get_mut(&id) else {
                return Ok(None);
            };
            obj = live;
            Some(goal)
        } else {
            None
        };

        if planted {
            obj.scrub_velocity_2d(0.);
            obj.set_status_moving(false);
            return Ok(None);
        }

        self.accept_march_route(id, tick, inputs, angle_position_goal, effects)
    }

    fn accept_march_route(
        &mut self,
        id: ObjectId,
        tick: MarchTick,
        inputs: MarchInputs,
        angle_position_goal: Option<AnglePositionGoal>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<MarchRoute>> {
        let MarchTick {
            pose_frame,
            enhanced,
            ..
        } = tick;
        let MarchInputs {
            ground_y,
            cell_type,
            deck_drop,
            underwater,
            ..
        } = inputs;
        let Some(obj) = self.objects.get_mut(&id) else {
            return Ok(None);
        };
        let has_move_goal = angle_position_goal.is_some()
            || obj.movement.target_position.is_some()
            || !obj.movement.path.is_empty();
        // C++ POSITION/ANGLE goals clear m_doFinalPosition.
        // NONE is the only case that may keep the slide.
        if has_move_goal && obj.locomotor_goal_type != LocoGoalType::None {
            obj.final_position.cancel();
        }
        let skip_loco_move = angle_position_goal.is_none() && awaiting_first_node(obj);
        // Restore the movement bit for the retained march. Both
        // the path follower and the animation bank consume it.
        if enhanced
            && has_move_goal
            && !skip_loco_move
            && !obj.status.moving
            && obj.is_kind_of(KindOf::Infantry)
            && matches!(obj.ai_state(), AIState::AttackMoving | AIState::Moving)
        {
            obj.set_status_moving(true);
        }
        // C++ Locomotor.cpp:1055 — treatAsAirborne skips appearance
        // 2D motive only. handleBehaviorZ, IS_BRAKING, braking cheat,
        // path advance, hover OVER_WATER, and arrival still run.
        let allow_2d_motive = obj.allows_airborne_motive_force()
            || !obj.height_treats_as_airborne(obj.get_position().y - ground_y - deck_drop);
        if obj.is_rappelling() {
            // C++ AIRappelState owns Z; handleBehaviorZ must not snap to Y=0.
            self.stamp_march_contact(id, ground_y, effects)?;
            return Ok(None);
        }

        if angle_position_goal.is_none()
            && !Self::select_march_locomotor(obj, cell_type, self.locomotor_definitions.receiving())
        {
            return Ok(None);
        }
        obj.is_blocked = false;
        if awaiting_first_node(obj) {
            // C++ returns UPDATE_SLEEP_FOREVER before the airborne
            // stamp and the blocked-speed reset (AIUpdate.cpp:2161).
            return Ok(None);
        }
        // A redirect can wait behind an entire preceding army.
        // The old route must not finish or steer in the meantime.
        if enhanced && obj.waiting_for_path && self.fieldcraft.room.marching(obj) {
            obj.set_physical_velocity(Vec3::Y * obj.physical_velocity().y);
            self.apply_owned_locomotor_z_with_effects(id, None, pose_frame, effects)?;
            return Ok(None);
        }

        // Project once, then set the support layer before the locomotor runs.
        let Some(target) = self.march_target(id, enhanced, angle_position_goal) else {
            return Ok(None);
        };
        if let MarchTarget::Ground(lead) = &target
            && let Some(layer) = lead.layer
        {
            self.set_owned_pathfinder_layer(id, layer);
        }
        let Some(obj) = self.objects.get_mut(&id) else {
            return Ok(None);
        };
        let blocked = angle_position_goal.is_none() && obj.num_frames_blocked > 0;
        if has_move_goal && !skip_loco_move {
            obj.apply_motive_force(glam::Vec3::ZERO, self.frame);
        }
        Self::stamp_route_model(obj, &self.pathfinding_system.grid, cell_type, has_move_goal);
        obj.apply_hover_over_water(underwater);
        // A terrain correction consumes this tick. A dying unit also
        // needs vertical motion and contact, but releases its speed cap
        // before the callbacks can inspect the body.
        let corrected = has_move_goal
            && !skip_loco_move
            && Self::correct_ground_position(obj, &self.pathfinding_system.grid, self.frame);
        if corrected || obj.host_skip_dead_locomotor() {
            if !corrected {
                Self::finish_blocked_speed(obj, blocked);
            }
            if self.apply_owned_locomotor_z_with_effects(id, None, pose_frame, effects)?
                && self.objects.contains_key(&id)
            {
                self.stamp_march_contact(id, ground_y, effects)?;
                if corrected && let Some(live) = self.objects.get_mut(&id) {
                    Self::finish_blocked_speed(live, blocked);
                }
            }
            return Ok(None);
        }

        Ok(Some(MarchRoute {
            target,
            allow_2d_motive,
            blocked,
        }))
    }
}

#[test]
fn deck_contact_and_airborne_sampling_follow_the_same_live_carrier() {
    let mut world = GameLogic::new();
    let carrier = ObjectId(1);
    let mut template = ThingTemplate::new("Carrier");
    template.parking_place = Some(crate::game_logic::ParkingPlaceMetadata {
        num_rows: 1,
        num_cols: 1,
        approach_height: 37.,
        landing_deck_height_offset: 12.,
        has_runways: false,
        park_in_hangars: false,
        heal_amount_per_second: 0.,
    });
    world
        .objects
        .insert(carrier, Object::new(template, carrier, Team::USA));
    let mut jet = Object::new(ThingTemplate::new("Jet"), ObjectId(2), Team::USA);
    jet.producer_id = Some(carrier);
    let sample = |jet: &Object| {
        world
            .sample_locomotor_march_inputs(jet.id, jet, true)
            .unwrap()
            .deck_drop
    };
    assert_eq!(world.carrier_deck_height_for(&jet), 12.);
    assert_eq!(
        world.physics_ground_y_with_deck(&jet, -0.).to_bits(),
        (-0.0f32).to_bits()
    );
    assert_eq!(sample(&jet), 0.);
    let _ = jet.apply_status_bits_upgrade_masks(&["DECK_HEIGHT_OFFSET"], &[]);
    assert_eq!(sample(&jet), 12.);
    assert_eq!(world.physics_ground_y_with_deck(&jet, 3.), 15.);
    jet.producer_id = Some(ObjectId(99));
    assert_eq!(sample(&jet), 0.);
    assert_eq!(world.physics_ground_y_with_deck(&jet, 3.), 3.);
}
