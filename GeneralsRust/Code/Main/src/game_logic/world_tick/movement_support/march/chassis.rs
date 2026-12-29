//! Execute steering against the live object. Rotation and position callbacks
//! can remove it, so reacquire the object before each subsequent phase.
use super::super::super::FlightTerrainView;
use super::steering::SteeringContext;
use super::*;
use crate::game_logic::ScriptPresentationEffects;
use generals_game_domain::math::PortableMath as _;
use generals_sim::object::locomotor_motion as motion;
use generals_sim::world_rules::MotionRules;

/// A position callback can invalidate both the actor and its terrain observations.
/// Keep them borrowed together only between callbacks.
struct Chassis<'a> {
    obj: &'a mut Object,
    ground: FlightTerrainView<'a>,
    rules: MotionRules,
}

impl GameLogic {
    fn live_chassis(&mut self, id: ObjectId) -> Option<Chassis<'_>> {
        Some(Chassis {
            obj: self.objects.get_mut(&id)?,
            ground: movement_terrain(
                &self.services.world_services,
                &self.pathfinding_system.grid,
                self.battle.terrain.as_ref(),
            ),
            rules: self.rules.motion_rules,
        })
    }

    fn sweep_chassis(
        &mut self,
        id: ObjectId,
        target: Vec3,
        check_grid: bool,
        pose_frame: u32,
        travel_pass: &mut TravelPass,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> Option<Chassis<'_>> {
        let position = self.sweep_locomotor_step(id, target, check_grid, travel_pass);
        if !self.publish_travel_position(id, position, pose_frame, effects) {
            return None;
        }
        self.live_chassis(id)
    }

    pub(super) fn advance_chassis(
        &mut self,
        id: ObjectId,
        goal: &MarchGoal,
        current_pos: Vec3,
        was_braking: bool,
        travel_pass: &mut TravelPass,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> bool {
        let Some(mut chassis) = self.live_chassis(id) else {
            return false;
        };
        // Preserve entry inertia even if the braking callback changes the actor.
        let rolling = chassis.obj.rolling_chassis();
        if was_braking && let Some(target) = chassis.braking_target(goal, current_pos, rolling) {
            let Some(live) =
                self.sweep_chassis(id, target, true, goal.pose_frame, travel_pass, effects)
            else {
                return false;
            };
            chassis = live;
            if chassis.is_projectile() {
                chassis.obj.motion.locomotor.is_braking = true;
            }
        }

        // Inertia can carry a rolling chassis even when airborne drive is disabled.
        if goal.allow_2d_motive || rolling {
            let target = chassis.horizontal_step(goal, rolling, was_braking);
            let Some(live) =
                self.sweep_chassis(id, target, false, goal.pose_frame, travel_pass, effects)
            else {
                return false;
            };
            chassis = live;
        }
        chassis.update_hover_water();
        true
    }

    pub(super) fn steer_chassis(
        &mut self,
        id: ObjectId,
        goal: &MarchGoal,
        approach: Approach,
        aim: MarchAim,
        travel_pass: &mut TravelPass,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Step> {
        let Some(mut obj) = self.objects.get_mut(&id) else {
            return Ok(Step::Interrupted);
        };
        let dt = goal.dt;
        let pose_frame = goal.pose_frame;
        let context = SteeringContext {
            grid: &self.pathfinding_system.grid,
            mode: self.rules.match_rules.game_mode,
            rules: self.rules.motion_rules,
            frame: self.timing.frame,
        };
        let Steering::Drive(plan) = aim.steering(obj, goal, approach, context) else {
            // C++ rotateTowardsPosition (full maxTurnRate,
            // no wheeled turnFactor) + applyMotiveForce(0).
            let max_turn = obj.march_turn_rate(self.rules.motion_rules) * dt;
            if self
                .rotate_owned_pivot_with_effects(id, aim.flat_target, max_turn, pose_frame, effects)
                .is_some()
                && self.objects.contains_key(&id)
            {
                self.stamp_stopped_motion(id, goal, effects)?;
            }
            return Ok(Step::Interrupted);
        };

        // Reset before the airborne-motive gate (Locomotor.cpp:1054).
        obj.motion.physics.physics_turning = crate::game_logic::PhysicsTurningType::TurnNone;
        if goal.allow_2d_motive {
            let entry = plan.sample_entry(obj, &aim);
            let angle = if matches!(entry, EntryMotion::Slide(_)) {
                plan.current_angle
            } else {
                let (target, turn_dt) = plan.rotation(obj, &aim, dt, self.rules.motion_rules, self.timing.frame);
                if self
                    .rotate_owned_towards_position_with_effects(
                        id, target, turn_dt, pose_frame, effects,
                    )
                    .is_none()
                {
                    return Ok(Step::Interrupted);
                }
                let Some(live) = self.objects.get_mut(&id) else {
                    return Ok(Step::Interrupted);
                };
                obj = live;
                plan.record_turn(obj, self.timing.frame, dt)
            };
            plan.apply_force(obj, entry, angle, dt, self.rules.motion_rules, travel_pass);
            aim.constrain_turn(
                obj, &self.pathfinding_system.grid, self.rules.motion_rules, goal, travel_pass,
            );
        }

        // Arrival observes the rotated pose before the vertical controller runs.
        let position = obj.get_position();
        let reached = goal.reached(obj, aim.current_pos);
        if !self.publish_travel_position(id, position, pose_frame, effects)
            || !self.objects.contains_key(&id)
        {
            return Ok(Step::Interrupted);
        }
        let z_goal = goal.angle_position_goal.map(|g| g.position.y);
        if !self.apply_owned_locomotor_z_with_effects(id, z_goal, pose_frame, effects)? {
            return Ok(Step::Interrupted);
        }
        Ok(if reached {
            Step::Reached
        } else {
            Step::Travelling
        })
    }
}

impl MarchAim {
    /// Use the steering bearing for both yaw and contact. Using the
    /// original route node here can push a centered hull back out of a gap.
    fn constrain_turn(
        &self,
        obj: &mut Object,
        grid: &crate::game_logic::PathfindingGrid,
        rules: MotionRules,
        goal: &MarchGoal,
        pass: &TravelPass,
    ) {
        let dt = goal.dt;
        if !rules.enhanced() || dt <= 0. {
            return;
        }
        if obj.motion.locomotor.loco_appearance == LocomotorAppearance::Treads
            && obj.motion.locomotor.turn_pivot_offset == 0.
            && obj.ai_state() == AIState::Moving
            && obj.needs_turning_room()
            && obj.checks_ground_path(goal.pose_frame)
            && let Some(step) = grid.pivot_runout(obj, self.flat_target, obj.march_turn_rate(rules) * dt)
        {
            let correction = (step / dt).clamp_length_max(obj.march_speed(rules));
            obj.set_physical_velocity(correction.with_y(obj.physical_velocity().y));
            obj.motion.locomotor.is_braking = false;
        } else if let Some(gap) = pass.crowd.channels.get(&obj.id) {
            gap.align_velocity(obj, dt, obj.march_speed(rules) * 0.5);
        }
    }
}

impl Chassis<'_> {
    fn is_projectile(&self) -> bool {
        self.obj.is_kind_of(KindOf::Projectile)
            || self.obj.identity.object_type == crate::game_logic::ObjectType::Projectile
    }

    fn braking_target(&self, goal: &MarchGoal, current_pos: Vec3, rolling: bool) -> Option<Vec3> {
        let obj = &*self.obj;
        // Releasing the brake restores the normal velocity step. A second
        // direct step toward the goal would cause a sideways hop.
        let enhanced_drive =
            self.rules.enhanced() && (goal.allow_2d_motive || rolling) && !self.is_projectile();
        if enhanced_drive && !(obj.motion.locomotor.is_braking && goal.allow_2d_motive) {
            return None;
        }
        // Apply the original goal delta to the post-height pose (Locomotor.cpp:1102).
        let posed = obj.get_position();
        let entry_target = posed + (goal.target_pos - current_pos);
        Some(
            if self.rules.enhanced()
                && obj.motion.pathfind_layer == PathfindLayerEnum::Ground as u8
                && !obj.is_kind_of(KindOf::Projectile)
            {
                creep_step(posed, entry_target, obj.forward_speed_2d().abs(), goal.dt)
            } else {
                obj.braking_cheat_step(posed, entry_target, goal.dt)
            },
        )
    }

    /// Integrate XZ once. A crest can impart vertical velocity, but the
    /// physics contact pass owns vertical integration.
    fn horizontal_step(&mut self, goal: &MarchGoal, rolling: bool, was_braking: bool) -> Vec3 {
        let obj = &mut *self.obj;
        let posed = obj.get_position();
        // Enhanced braking still travels on the tick the brake is applied.
        if obj.motion.locomotor.is_braking && goal.allow_2d_motive && !(self.rules.enhanced() && !was_braking) {
            return posed;
        }
        obj.motion.locomotor.horizontal_stepped_frame = Some(goal.pose_frame);
        let v = obj.physical_velocity();
        let travel = Vec3::new(v.x * goal.dt, 0., v.z * goal.dt);
        let stepped = posed + travel;
        if obj.checks_ground_path(goal.pose_frame)
            && let Some((stop, along)) = self
                .ground
                .grid
                .march_contact(obj, posed, stepped, self.rules)
        {
            obj.set_physical_velocity(along.with_y(v.y));
            obj.motion.blocking.is_blocked = true;
            return stop;
        }
        if rolling
            && self.rules.enhanced()
            && obj.motion.pathfind_layer == PathfindLayerEnum::Ground as u8
            && (posed.y - goal.ground_y).abs() < 0.05
            && v.y <= 0.0
            && travel.length_squared() > 0.01
        {
            let rear = posed - travel;
            if let (Some(back), Some(front)) = (
                self.ground.terrain_height_if_present(rear.x, rear.z),
                self.ground.terrain_height_if_present(stepped.x, stepped.z),
            ) {
                let lift = crest_velocity(
                    back,
                    goal.ground_y,
                    front,
                    travel.length(),
                    obj.jump_gravity_per_tick_squared(),
                );
                if lift > 0. {
                    obj.set_physical_velocity(
                        v.with_y(lift * generals_sim::time::LOGIC_FRAMES_PER_SECOND),
                    );
                }
            }
        }
        stepped
    }

    // Hover checks the final post-sweep cell (Locomotor.cpp:1869).
    fn update_hover_water(&mut self) {
        if self.obj.motion.locomotor.loco_appearance != LocomotorAppearance::Hover {
            return;
        }
        let p = self.obj.get_position();
        let terrain = self.ground.logical.map(crate::read_or_recover);
        let mapless_water = || {
            self.ground
                .terrain
                .is_some_and(|t| t.is_underwater_at_world(p))
        };
        let under = if let Some(terrain) = terrain.as_ref() {
            let heights = terrain.height_map();
            match terrain.regions().water_column_at(p.x, p.z, heights) {
                Some(column) => column.submerged_height().is_some(),
                None => !heights.has_height_map() && mapless_water(),
            }
        } else {
            mapless_water()
        };
        self.obj.apply_hover_over_water(under);
    }
}

/// Only a slide skips rotation. Other locomotors retain the direction
/// and signed speed they had before rotation (Locomotor.cpp:2337-2346).
enum EntryMotion {
    Slide(Vec3),
    Other { direction: Vec3, speed: f32 },
    Facing,
}

impl DrivePlan {
    fn sample_entry(&self, obj: &Object, aim: &MarchAim) -> EntryMotion {
        let MarchAim {
            current_pos,
            flat_target,
            departure,
            direction,
            ..
        } = *aim;
        let slide_goal_speed = self.slide_goal_speed;
        // Leftover Other/Hover (move_ground.rs:511-531):
        // threshold = per-frame goalSpeed * parse_duration_real.
        // Sim keeps the C++ ground plane in XY; Main's
        // horizontal plane is XZ, so swizzle at the boundary.
        let slide_current = Vec3::new(current_pos.x, current_pos.z, current_pos.y);
        let slide_target = Vec3::new(flat_target.x, flat_target.z, flat_target.y);
        let sliding = departure.is_some()
            || motion::evaluate_ultra_accurate_slide(
                obj.motion.locomotor.loco_appearance,
                obj.motion.locomotor.ultra_accurate,
                obj.ultra_accurate_slide_factor(),
                slide_goal_speed,
                slide_current,
                slide_target,
            );
        if sliding {
            EntryMotion::Slide(direction.with_y(0.))
        } else if obj.motion.locomotor.loco_appearance == LocomotorAppearance::Other {
            let entry = obj.unit_direction_vector_2d();
            EntryMotion::Other {
                direction: Vec3::new(entry.x, 0.0, entry.y),
                speed: obj.forward_speed_2d(),
            }
        } else {
            EntryMotion::Facing
        }
    }

    fn rotation(
        &self,
        obj: &Object,
        aim: &MarchAim,
        dt: f32,
        rules: MotionRules,
        frame: u32,
    ) -> (Vec3, f32) {
        let Self {
            desired_angle,
            current_angle,
            move_backwards,
            wheeled,
            reverse_aim,
            ..
        } = *self;
        let MarchAim {
            current_pos,
            flat_target,
            ..
        } = *aim;
        // Wheels pivot around flat_target, or the reflected
        // point on a nearby reverse (Locomotor.cpp:1447-1454).
        // Legs and climbers keep a far point on the biased
        // heading so wander and the climb π flip survive.
        let rotate_goal = if wheeled {
            reverse_aim.unwrap_or(flat_target)
        } else {
            glam::Vec3::new(
                current_pos.x + desired_angle.p_cos() * 1000.0,
                current_pos.y,
                current_pos.z + (-desired_angle.p_sin()) * 1000.0,
            )
        };
        let rotate_goal = side_drag_aim(obj, rotate_goal, current_pos, self.rates, move_backwards);
        let turn_dt = if obj.motion.locomotor.loco_appearance == LocomotorAppearance::Treads {
            let bearing = (-(rotate_goal.z - current_pos.z)).p_atan2(rotate_goal.x - current_pos.x);
            let left = (bearing - current_angle + std::f32::consts::PI)
                .rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            // All tracked hulls build up yaw at the same rate, including
            // scripted battles. Only this tick's rotation uses the ramp.
            dt * obj.swing(rules, left) * obj.wind_up(rules, left, frame, dt)
        } else {
            dt
        };

        (rotate_goal, turn_dt)
    }

    fn record_turn(&self, obj: &mut Object, frame: u32, dt: f32) -> f32 {
        let now = obj.get_orientation();
        if dt > 0. {
            let turned = (now - self.current_angle + std::f32::consts::PI)
                .rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            obj.motion.blocking.spin = (frame, turned / dt);
        }
        now
    }

    fn apply_force(
        &self,
        obj: &mut Object,
        entry: EntryMotion,
        new_angle: f32,
        dt: f32,
        rules: MotionRules,
        travel_pass: &mut TravelPass,
    ) {
        let sliding = matches!(entry, EntryMotion::Slide(_));
        let Self {
            speed,
            legs_forward_speed,
            current_angle,
            back_into_post,
            wheeled,
            move_backwards,
            ..
        } = *self;
        let DriveRates {
            grip,
            traction,
            braking,
            ..
        } = self.rates;
        let signed_speed = if move_backwards { -speed } else { speed };
        let accel = self.rates.acceleration * grip * traction;
        let rates = motion::LocomotorForceFacts {
            appearance: obj.motion.locomotor.loco_appearance,
            signed_goal_speed: signed_speed,
            forward_speed: 0.,
            acceleration: accel,
            braking,
            braking_factor: obj.motion.locomotor.braking_factor,
            move_backwards,
            dt,
        };
        let force = |forward_speed| motion::LocomotorForceFacts {
            forward_speed,
            ..rates
        };
        let mut velocity = obj.physical_velocity();
        if let Some(forward) = legs_forward_speed
            && !sliding
            && !back_into_post
        {
            let impulse = travel_pass.walking_impulse(new_angle, force(forward));
            if impulse != Vec3::ZERO {
                velocity += impulse;
            }
        } else {
            let heading = if let EntryMotion::Slide(direction) = entry {
                direction
            } else {
                glam::Vec3::new(new_angle.p_cos(), 0.0, -new_angle.p_sin())
            };
            // Resolve acceleration and braking along travel, keeping
            // the hull and its turret frame facing forwards.
            let heading = if back_into_post { -heading } else { heading };
            if wheeled
                && rules.enhanced()
                && !sliding
                && !obj.is_significantly_above_terrain()
                && new_angle != current_angle
            {
                velocity = rolling_velocity(velocity, current_angle, heading, grip);
            }
            let (force_direction, forward) = match entry {
                EntryMotion::Other { direction, speed } => (direction, speed),
                _ => (
                    heading,
                    legs_forward_speed.unwrap_or_else(|| velocity.dot(heading)),
                ),
            };
            let applied = motion::evaluate_locomotor_force_step(force(forward));
            if applied != 0.0 {
                velocity += force_direction * applied;
            }
        }
        obj.set_physical_velocity(velocity);
    }
}

/// Turn the rolling component with the tyres, preserving vertical velocity
/// and limiting the horizontal speed to its pre-turn value.
fn rolling_velocity(v: Vec3, current_angle: f32, heading: Vec3, grip: f32) -> Vec3 {
    let old = Vec3::new(current_angle.p_cos(), 0., -current_angle.p_sin());
    let rolling = v.dot(old);
    let turned = (heading - old) * (rolling * grip.clamp(0., 1.));
    let candidate = v + turned;
    let speed2 = v.with_y(0.).length_squared();
    let next2 = candidate.with_y(0.).length_squared();
    let scale = if next2 > speed2 {
        (speed2 / next2).sqrt()
    } else {
        1.
    };
    (candidate * scale).with_y(v.y)
}

/// The last few steps onto the goal: slower and slower instead of at a steady
/// crawl that ends in a jolt.
fn creep_step(at: Vec3, goal: Vec3, speed: f32, dt: f32) -> Vec3 {
    let left = (goal - at).with_y(0.);
    let dist = left.length();
    if dist <= 0.001 {
        return Vec3::new(goal.x, at.y, goal.z);
    }
    at + left * (speed.max((5. * dist).clamp(2.5, 10.)) * dt / dist).min(1.)
}

/// Enhanced split grip: the dragging side yaws the hull toward it. Bias the
/// steering point by the side pull, faded with forward speed so a hull
/// creeping onto its goal steers true and still arrives. Even ground
/// (`pull == 0`, always in Classic) returns the point unchanged.
fn side_drag_aim(obj: &Object, aim: Vec3, from: Vec3, rates: DriveRates, reverse: bool) -> Vec3 {
    let DriveRates { pull, cruise: max_speed, .. } = rates;
    if pull == 0. || reverse {
        return aim;
    }
    if !(max_speed > 0.) {
        return aim;
    }
    let heading = obj.unit_direction_vector_2d();
    let velocity = obj.physical_velocity();
    let forward = velocity.x * heading.x + velocity.z * heading.y;
    let bias = pull * (forward / max_speed).clamp(0., 1.);
    if bias == 0. {
        return aim;
    }
    // Orientation angle a faces (cos a, -sin a); raise it by `bias`.
    let (sin, cos) = bias.p_sin_cos();
    let (x, z) = (aim.x - from.x, aim.z - from.z);
    Vec3::new(
        from.x + x * cos + z * sin,
        aim.y,
        from.z - x * sin + z * cos,
    )
}

#[test]
fn steering_transfers_rolling_speed_without_creating_energy_or_changing_lift() {
    let approach = Vec3::new(8., -3., 0.);
    assert_eq!(rolling_velocity(approach, 0., Vec3::Z, 0.), approach);
    let corner = rolling_velocity(approach, 0., Vec3::Z, 1.);
    assert!(corner.abs_diff_eq(Vec3::new(0., -3., 8.), 1e-5));

    // A sideways shove already points along the new heading. Adding the
    // entire rolling speed to it would accelerate the vehicle in a turn.
    let pushed = Vec3::new(8., 3., 6.);
    let result = rolling_velocity(pushed, 0., Vec3::Z, 1.);
    assert_eq!(result.y, pushed.y);
    assert!((result.with_y(0.).length() - 10.).abs() < 1e-5);
}
