//! Dispatch a route step and commit its arrival. Steering chooses a bearing
//! and speed. The chassis applies rotation, force and swept travel in order.
mod chassis;
mod steering;

use super::arrival::Arrival;
use super::*;
use generals_game_domain::math::PortableMath as _;
use glam::Vec3Swizzles as _;

impl MarchGoal {
    fn reached(&self, obj: &Object, from: Vec3) -> bool {
        let distance = obj.host_locomotor_distance_to_goal(from, self.target_pos);
        if self.angle_position_goal.is_some() || !(distance < self.close_enough) {
            return false;
        }
        if obj.movement.has_next_path_node() {
            return true;
        }
        obj.movement.path.last().is_none_or(|last| {
            generals_sim::object::path_progression::evaluate_final_path_arrival(
                distance,
                self.close_enough,
                horiz(from, *last),
                self.z_motive,
            )
        })
    }
}

/// Grip and braking sampled before the chassis begins turning.
#[derive(Clone, Copy)]
struct DriveRates {
    cruise: f32,
    acceleration: f32,
    grip: f32,
    braking: f32,
    /// Enhanced split grip: heading bias toward the weak side at full speed.
    pull: f32,
    /// Enhanced split grip: share of the drive the hull still puts down.
    traction: f32,
}

struct Approach {
    rates: DriveRates,
    speed: f32,
    desired_angle: f32,
    on_path_dist: f32,
    was_braking: bool,
}

impl MarchGoal {
    fn requested_speed(&self, obj: &mut Object, outcome: &mut MarchOutcome, cruise: f32) -> f32 {
        let Self {
            angle_position_goal,
            ground_y,
            deck_drop,
            ..
        } = *self;
        let current_pos = obj.get_position();
        // C++ AIUpdate.cpp:2145-2148. FAST_AS_POSSIBLE stays at max.
        // Climb flags live in moveTowardsPositionClimb, after the blocked return.
        let mut speed =
            angle_position_goal.map_or(cruise, |goal| goal.speed);
        if angle_position_goal.is_none() && obj.motion.locomotor.desired_speed < speed {
            speed = obj.motion.locomotor.desired_speed.max(0.0);
        }
        // C++ POSITION_EXPLICIT skips only the bump-speed cap
        // (AIUpdate.cpp:2197). It still calls locoUpdate with
        // &blocked ( :2149 ), so the scrub and pivot run.
        if angle_position_goal.is_none()
            && obj.motion.locomotor.locomotor_goal_type != LocoGoalType::PositionExplicit
        {
            let speed_decision = obj.decide_do_locomotor_blocked_speed(speed);
            // AIUpdate.cpp:2208 else. Do not clear when the cap branch ran.
            if outcome.blocked && speed_decision.clear_blocked_out_parameter {
                outcome.blocked = false;
            }
            speed = speed_decision.speed;
        }
        if outcome.blocked {
            let air = (obj.motion.locomotor.locomotor_surfaces & generals_sim::pathfinding::SURFACE_AIR) != 0;
            let airborne =
                air && obj.height_treats_as_airborne(current_pos.y - ground_y - deck_drop);
            // AIUpdate.cpp:2270 clamps whenever this frame's
            // blocked out-param is false, including the
            // desiredSpeed > velocity clear at Locomotor.cpp:1018.
            if speed > obj.physical_velocity().length() || airborne {
                outcome.blocked = false;
                if obj.motion.blocking.num_frames_blocked > 1 {
                    obj.motion.blocking.num_frames_blocked = 1;
                }
            }
        }

        speed
    }

    fn approach(
        &self,
        obj: &mut Object,
        mut speed: f32,
        aim: &MarchAim,
        rates: DriveRates,
    ) -> Approach {
        let mut desired_angle = aim.angle;
        let dist = aim.dist;
        let Self {
            target_pos,
            climber_ahead_y,
            angle_position_goal,
            ..
        } = *self;
        let current_pos = obj.get_position();
        // C++ moveTowardsPositionClimb (Locomotor.cpp:1704-1739) only if the blocked check did not return.
        if matches!(obj.motion.locomotor.loco_appearance, LocomotorAppearance::Climber) {
            // A blocked line-check returns the segment start,
            // whose Y is the unit. C++ dz uses goalPos.z
            // (Locomotor.cpp:1710), the path node.
            let climb_goal = obj.movement.current_path_position().unwrap_or(target_pos);
            let backwards = obj.update_climber_flags(current_pos, climb_goal, climber_ahead_y);
            if backwards {
                desired_angle += std::f32::consts::PI;
            }
            speed *= obj.climber_slope_speed_scale(current_pos.y, climber_ahead_y);
        }

        // C++ Path::computePointOnPath distAlongPath (AIPathfind.cpp:997)
        // then locoUpdate_moveTowardsPosition raise (Locomotor.cpp:980-992).
        // doLocomotor uses flight only when !isDoingGroundMovement
        // (AIUpdate.cpp:2173-2176). Hover stays on distAlongPath.
        let airborne = !crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(obj);
        let cursor = &obj.movement.path_cursor;
        let mut on_path_dist = if angle_position_goal.is_some() {
            99999.0
        } else if obj.host_uses_close_enough_dist_3d() {
            // Leftover unused `get_locomotor_distance_to_goal`
            // FROM_CENTER_3D to last node (AIUpdate.cpp:2448-2456).
            let dest = obj.movement.path.last().copied().unwrap_or(target_pos);
            obj.host_locomotor_distance_to_goal(current_pos, dest)
        } else if let Some(start) = cursor.previous().or(cursor.current()) {
            Object::route_distance(&obj.movement.path, Some(start), current_pos, airborne)
        } else {
            dist
        };
        // C++ passes onPathDistToGoal + getPathExtraDistance()
        // into locoUpdate, so the clear and the 2× raise both
        // see it (AIUpdate.cpp:2219, Locomotor.cpp:941 and :985).
        if angle_position_goal.is_none() {
            on_path_dist += obj.motion.navigation.path_extra_distance.max(0.0);
        }
        if obj.motion.locomotor.locomotor_goal_type == LocoGoalType::PositionExplicit {
            // C++ AIUpdate.cpp:2150. Explicit goals pass 0, not the path.
            on_path_dist = aim.departure.map_or(0., |_| dist);
        }
        // C++ reads OBJECT_STATUS_BRAKING before setStatus.
        // Far-clear and the 2× raise update the locomotor flag
        // only; the pose cheat must keep this earlier value.
        let was_braking = obj.motion.locomotor.is_braking;
        // C++ Locomotor.cpp:941-946 — far-from-goal IS_BRAKING
        // clear is unconditional (NO_SLOW_DOWN only skips the
        // appearance approach-brake, not this un-latch).
        if generals_sim::object::locomotor_motion::evaluate_far_braking_clear(
            on_path_dist,
            rates.cruise,
            rates.braking,
        ) {
            obj.motion.locomotor.is_braking = false;
            obj.motion.locomotor.braking_factor = 1.0;
        }
        on_path_dist = obj.raise_on_path_dist_to_goal(dist, on_path_dist);
        // C++ Locomotor.cpp:1047-1049 is after the :989 2× latch.
        // Wings clear wins, including when the unit is close.
        // was_braking already sampled the pose bit.
        if matches!(obj.motion.locomotor.loco_appearance, LocomotorAppearance::Wings) {
            obj.motion.locomotor.is_braking = false;
        }

        Approach {
            rates,
            speed,
            desired_angle,
            on_path_dist,
            was_braking,
        }
    }
}

impl GameLogic {
    // A height callback can retire the mover. Only reset its speed cap if
    // that same mover made it through the height pass to contact.
    fn stamp_stopped_motion(
        &mut self,
        id: ObjectId,
        goal: &MarchGoal,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let z_goal = goal.angle_position_goal.map(|g| g.position.y);
        if self.apply_owned_locomotor_z_with_effects(id, z_goal, goal.pose_frame, effects)?
            && self.objects.contains_key(&id)
        {
            self.drive_owned_contact_with_effects(
                id,
                crate::game_logic::object::StampContact::Start(goal.ground_y),
                Object::step_stamp_contact_with_effects,
                effects,
            )?;
            return Ok(true);
        }
        Ok(false)
    }

    fn hold_blocked(
        &mut self,
        id: ObjectId,
        goal: &MarchGoal,
        flat_target: Vec3,
        speed: f32,
        outcome: &mut MarchOutcome,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let MarchGoal { dt, pose_frame, .. } = *goal;
        let Some(mut obj) = self.objects.get_mut(&id) else {
            return Ok(false);
        };
        obj.scrub_velocity_2d(speed);
        if obj.motion.locomotor.wander_width_factor == 0.0 {
            // C++ Locomotor.cpp:1035: blocked stays set only
            // while the pivot yaw is not TURN_NONE. AIUpdate.cpp:2270
            // then clamps m_blockedFrames back to 1.
            let max_turn = obj.march_turn_rate(self.rules.motion_rules) * dt;
            let _ = obj;
            let Some((turning, _)) = self.rotate_owned_pivot_with_effects(
                id,
                flat_target,
                max_turn,
                pose_frame,
                effects,
            ) else {
                return Ok(false);
            };

            obj = match self.objects.get_mut(&id) {
                Some(object) => object,
                None => return Ok(false),
            };

            if turning == crate::game_logic::PhysicsTurningType::TurnNone {
                outcome.blocked = false;
                if obj.motion.blocking.num_frames_blocked > 1 {
                    obj.motion.blocking.num_frames_blocked = 1;
                }
            }
        }

        if self.stamp_stopped_motion(id, goal, effects)?
            && let Some(obj) = self.objects.get_mut(&id)
        {
            obj.motion.blocking.cur_max_blocked_speed = 999_999.0;
        }
        Ok(false)
    }

    fn maintain_coincident_goal(
        &mut self,
        id: ObjectId,
        goal: &MarchGoal,
        outcome: &mut MarchOutcome,
        travel_pass: &mut TravelPass,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let MarchGoal {
            dt,
            pose_frame,
            target_pos,
            angle_position_goal,
            ..
        } = *goal;
        let Some(mut obj) = self.objects.get_mut(&id) else {
            return Ok(false);
        };
        // Position goals still drive altitude when XZ is coincident.
        // C++ moveTowardsPosition invalidates maintainPos and
        // applies handleBehaviorZ(goal) once after appearance.
        let position_goal = angle_position_goal.is_some()
            || matches!(
                obj.motion.locomotor.locomotor_goal_type,
                LocoGoalType::PositionOnPath | LocoGoalType::PositionExplicit
            );
        if position_goal {
            obj.motion.locomotor.maintain_pos_valid = false;
        }
        let _ = obj;
        if !self.maintain_owned_locomotor_appearance_with_effects(
            id,
            dt,
            pose_frame,
            travel_pass,
            effects,
        ) {
            return Ok(false);
        }
        obj = match self.objects.get_mut(&id) {
            Some(object) => object,
            None => return Ok(false),
        };
        let goal_y = if position_goal {
            Some(target_pos.y)
        } else {
            obj.motion.locomotor.maintain_pos.map(|p| p.y)
        };
        let z_goal = goal_y;
        let _ = obj;
        if !self.apply_owned_locomotor_z_with_effects(id, z_goal, pose_frame, effects)? {
            return Ok(false);
        }
        obj = match self.objects.get_mut(&id) {
            Some(object) => object,
            None => return Ok(false),
        };
        // C++ friend_endingMove only runs from the move state.
        // Idle maintain (goal still coincident) must not clear
        // the queue or the ignored obstacle.
        if generals_sim::object::friend_ending_move_ordered(
            generals_sim::object::MovementCompletionFacts {
                angle_position_goal: angle_position_goal.is_some(),
                explicit_position_goal: obj.motion.locomotor.locomotor_goal_type == LocoGoalType::PositionExplicit,
                move_state: matches!(obj.ai_state(), AIState::Moving),
                attack_move_state: matches!(obj.ai_state(), AIState::AttackMoving),
                temporary_move: obj.has_temporary_ai_move(),
                has_next_path_node: obj.movement.has_next_path_node(),
            },
        ) {
            return Ok(self.arrive_at_goal(
                id,
                goal,
                Arrival::Coincident,
                outcome,
                travel_pass,
                effects,
            ));
        }
        Ok(true)
    }
}

/// A pivot has no translational impulse. A drive retains the pre-turn
/// samples through rotation callbacks that may replace the active object.
enum Steering {
    Pivot,
    Drive(DrivePlan),
}

struct DrivePlan {
    rates: DriveRates,
    speed: f32,
    desired_angle: f32,
    current_angle: f32,
    legs_forward_speed: Option<f32>,
    back_into_post: bool,
    wheeled: bool,
    reverse_aim: Option<Vec3>,
    move_backwards: bool,
    /// Slide distance is based on speed before approach braking.
    slide_goal_speed: f32,
}

enum Step {
    Interrupted,
    Travelling,
    Reached,
}

/// A leg's horizontal geometry. A steering correction changes the bearing
/// and pivot target together, keeping the original distance for braking.
struct MarchAim {
    angle: f32,
    current_pos: Vec3,
    flat_target: Vec3,
    direction: Vec3,
    dist: f32,
    departure: Option<HoverDeparture>,
}

impl MarchAim {
    fn redirect(&mut self, heading: Vec3) {
        self.angle = (-heading.z).p_atan2(heading.x);
        self.direction = heading;
        self.flat_target = self.current_pos + heading * self.dist;
    }

    fn follow_channel(&mut self, forward: Vec3, rates: &mut DriveRates) {
        self.redirect(forward);
        // Countersteer against uneven grip. Otherwise the extra yaw toward the
        // softer track makes an exact fit brake again as soon as it accelerates.
        rates.pull = 0.;
    }
}

impl Object {
    pub(in crate::game_logic) fn needs_turning_room(&self) -> bool {
        self.motion.blocking.standstill.1 >= 10 && self.motion.blocking.ignored_obstacle_id.is_none()
    }
}

impl GameLogic {
    // Thrust has its own 3D controller. Reacquire the object after each
    // callback before stamping the airborne target (Locomotor.cpp:1104).
    fn advance_thrust(
        &mut self,
        id: ObjectId,
        goal: &MarchGoal,
        current_pos: Vec3,
        approach: Approach,
        outcome: &mut MarchOutcome,
        travel_pass: &mut TravelPass,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(obj) = self.objects.get(&id) else {
            return Ok(false);
        };
        let MarchGoal {
            target_pos,
            angle_position_goal,
            pose_frame,
            ..
        } = *goal;
        let Approach {
            on_path_dist,
            speed,
            was_braking,
            ..
        } = approach;
        let surface_y = movement_terrain(
            &self.services.world_services,
            &self.pathfinding_system.grid,
            self.battle.terrain.as_ref(),
        )
        .surface_at(obj.get_position(), obj.motion.surface.ground_height);
        if !self.move_owned_thrust_with_effects(
            id,
            crate::game_logic::object::ThrustGoal {
                position: target_pos,
                path_distance: on_path_dist,
                speed,
            },
            pose_frame,
            was_braking,
            surface_y,
            effects,
        ) {
            return Ok(false);
        }
        if !self.objects.contains_key(&id) {
            return Ok(false);
        }
        let z_goal = angle_position_goal.map(|goal| goal.position.y);
        if !self.apply_owned_locomotor_z_with_effects(id, z_goal, pose_frame, effects)? {
            return Ok(false);
        }
        let Some(obj) = self.objects.get_mut(&id) else {
            return Ok(false);
        };
        obj.stamp_airborne_target_from_locomotor();
        if goal.reached(obj, current_pos) {
            self.arrive_at_goal(id, goal, Arrival::Thrust, outcome, travel_pass, effects);
        }
        Ok(false)
    }

    /// Path cells guide XZ travel. The vertical controller handles altitude.
    fn march_aim(
        &self,
        obj: &Object,
        goal: &MarchGoal,
        travel_pass: &mut TravelPass,
    ) -> Option<MarchAim> {
        let current_pos = obj.get_position();
        let mut flat_target = goal.target_pos.with_y(current_pos.y);
        if obj.motion.locomotor.loco_appearance == LocomotorAppearance::Climber
            && (flat_target - current_pos).xz().length_squared() < 1.0e-4
            && let Some(node) = obj.movement.current_path_position()
        {
            flat_target = node.with_y(current_pos.y);
        }
        // Hover departures translate independently of fuselage yaw.
        let departure = if goal.angle_position_goal.is_none() && self.rules.motion_rules.enhanced() {
            hover_departure(obj, current_pos, goal.target_pos.y, self.timing.frame)
        } else {
            None
        };
        if let Some(slide) = departure {
            flat_target = slide.goal;
        }
        let (direction, dist, angle) = travel_pass.leg_geometry(flat_target - current_pos);
        (direction.length() > 0.).then_some(MarchAim {
            current_pos,
            flat_target,
            direction,
            dist,
            angle,
            departure,
        })
    }

    fn drive_rates(&self, obj: &Object, grip: f32, ground_y: f32) -> DriveRates {
        let tracked = obj.motion.locomotor.loco_appearance == LocomotorAppearance::Treads;
        let (cruise, acceleration, braking) = obj.drive_limits(self.rules.motion_rules);
        let braking = braking
            * crate::game_logic::ground_surface::braking_bite(grip, tracked);
        let sides = obj.side_grip(self.rules.motion_rules, self.battle.environment.ground_surface.as_ref(), ground_y);
        DriveRates {
            cruise,
            acceleration,
            grip,
            braking,
            pull: sides.pull(),
            traction: sides.traction(),
        }
    }

    fn street_footing(&self, obj: &Object, goal: &MarchGoal, footing: f32, rates: DriveRates) -> f32 {
        if !obj.road_chassis() || !self.rules.motion_rules.enhanced() || self.battle.environment.landscape.ground.is_empty()
        {
            return footing;
        }
        let pace = rates.cruise;
        let end = obj
            .movement
            .current_path_position()
            .unwrap_or(goal.target_pos);
        let limit = super::super::street_traffic::approach_limit(
            &self.battle.environment.landscape.ground,
            obj.get_position(),
            end,
            pace,
            rates.braking,
        );
        footing.min(limit / pace.max(1.))
    }

    /// Vary walking speed by identity, without consuming simulation RNG.
    fn march_pace(&self, obj: &Object) -> f32 {
        if self.logistics.field_operations.fieldcraft.room.lingers(obj.id, self.timing.frame) {
            return 0.;
        }
        if self.rules.motion_rules.enhanced() && obj.motion.locomotor.loco_appearance == LocomotorAppearance::LegsTwo {
            let dash = if self.logistics.field_operations.fieldcraft.dashing(obj.id) {
                1.35
            } else {
                1.
            };
            return dash * (0.95 + 0.1 * crate::game_logic::gunnery::noise(obj.id.0, 32));
        }
        1.
    }

    pub(super) fn march_toward_goal(
        &mut self,
        id: ObjectId,
        goal: MarchGoal,
        outcome: &mut MarchOutcome,
        travel_pass: &mut TravelPass,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(obj) = self.objects.get(&id) else {
            return Ok(false);
        };
        let Some(mut aim) = self.march_aim(obj, &goal, travel_pass) else {
            return self.maintain_coincident_goal(id, &goal, outcome, travel_pass, effects);
        };
        let grip = obj.ground_grip(
            self.rules.motion_rules,
            self.battle.environment.ground_surface.as_ref(),
            goal.ground_y,
        );
        let footing = obj.ground_footing(
            self.rules.motion_rules,
            self.battle.environment.ground_surface.as_ref(),
            goal.ground_y,
        );
        let mut rates = self.drive_rates(obj, grip, goal.ground_y);
        let traffic = if goal.angle_position_goal.is_none() {
            let left = if obj.movement.has_next_path_node() {
                f32::INFINITY
            } else {
                aim.dist
            };
            self.find_way(&mut travel_pass.crowd, obj, aim.direction, left)
        } else {
            None
        };
        let footing = self.street_footing(obj, &goal, footing, rates);
        let pace = self.march_pace(obj);
        let Some(obj) = self.objects.get_mut(&id) else {
            return Ok(false);
        };
        obj.motion.locomotor.maintain_pos_valid = false;
        let mut speed = goal.requested_speed(obj, outcome, rates.cruise) * footing * pace;
        // A blocked unit holds the original route target. Apply avoidance
        // only after that decision, before calculating the braking distance.
        if outcome.blocked {
            return self.hold_blocked(id, &goal, aim.flat_target, speed, outcome, effects);
        }
        if let Some(course) = traffic {
            aim.redirect(course.heading);
            speed = speed.min(course.speed_limit);
        }
        // Lining up exactly is a courtesy to the walls. Do not insist on it.
        if obj.wedged() {
            travel_pass.crowd.channels.remove(&id);
        }
        if let Some(gap) = travel_pass.crowd.channels.get(&id) {
            aim.follow_channel(gap.forward(), &mut rates);
        }
        let current_pos = aim.current_pos;
        let approach = goal.approach(obj, speed, &aim, rates);
        // C++ moveTowardsPositionLegs returns without scrubbing
        // velocity. Wheels, treads, and other do not check this.
        let goal_y = goal.raw_goal_y.unwrap_or(goal.target_pos.y);
        if matches!(obj.motion.locomotor.loco_appearance, LocomotorAppearance::LegsTwo)
            && obj.downhill_only_blocks_goal(current_pos.y, goal_y)
        {
            self.stamp_stopped_motion(id, &goal, effects)?;
            return Ok(false);
        }
        if obj.motion.locomotor.loco_appearance == LocomotorAppearance::Thrust {
            return self.advance_thrust(
                id,
                &goal,
                current_pos,
                approach,
                outcome,
                travel_pass,
                effects,
            );
        }
        let was_braking = approach.was_braking;
        let reached = match self.steer_chassis(id, &goal, approach, aim, travel_pass, effects)? {
            Step::Interrupted => return Ok(false),
            Step::Reached => true,
            Step::Travelling => false,
        };
        if !self.advance_chassis(id, &goal, current_pos, was_braking, travel_pass, effects) {
            return Ok(false);
        }
        Ok(!reached
            || self.arrive_at_goal(id, &goal, Arrival::Travel, outcome, travel_pass, effects))
    }
}

#[test]
fn following_a_channel_countersteers_without_restoring_lost_traction() {
    let mut aim = MarchAim {
        current_pos: Vec3::ZERO,
        flat_target: 25. * Vec3::X,
        direction: Vec3::X,
        angle: 0.,
        dist: 25.,
        departure: None,
    };
    let mut rates = DriveRates {
        cruise: 60.,
        acceleration: 120.,
        grip: 0.7,
        braking: 80.,
        pull: -0.02,
        traction: 0.65,
    };
    aim.follow_channel(-Vec3::Z, &mut rates);
    assert_eq!(aim.flat_target, -25. * Vec3::Z);
    assert_eq!(rates.pull, 0.);
    assert_eq!(rates.grip, 0.7);
    assert_eq!(rates.traction, 0.65);
    assert_eq!(rates.braking, 80.);
}

#[test]
fn avoiding_traffic_preserves_the_original_braking_distance_and_altitude() {
    let current_pos = Vec3::new(105., 32., 85.);
    let mut aim = MarchAim {
        current_pos,
        flat_target: current_pos + 25. * Vec3::X,
        direction: Vec3::X,
        angle: 0.,
        dist: 25.,
        departure: None,
    };
    aim.redirect(-Vec3::Z);
    assert_eq!(aim.flat_target, Vec3::new(105., 32., 60.));
    assert_eq!(aim.direction, -Vec3::Z);
    assert_eq!(aim.dist, 25.);
    assert!((aim.angle - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
}

#[test]
fn hull_clearance_checks_both_direction_and_distance() {
    let mut world = GameLogic::new();
    let grid = &mut world.pathfinding_system.grid;
    *grid = PathfindingGrid::new(400., 400., 10.);
    let cell = grid.world_to_grid(Vec3::new(105., 0., 105.));
    grid.set_blocked(cell, true);

    let mut template = ThingTemplate::new("RankProbe");
    template.add_kind_of(KindOf::Vehicle);
    template.geometry.geometry_info.authored = true;
    template.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Box;
    template.geometry.geometry_info.major_radius = 8.;
    template.geometry.geometry_info.minor_radius = 4.;
    template.geometry.geometry_info.height = 10.;
    let mut tank = Object::new(template, ObjectId(1), Team::USA);
    tank.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    tank.set_position(Vec3::new(91., 0., 105.));
    assert!(!grid.can_enter_heading(&tank, Vec3::X, 20.));
    assert!(grid.can_enter_heading(&tank, -Vec3::X, 20.));
    assert!(grid.can_enter_heading(&tank, Vec3::X, 0.25));
}
