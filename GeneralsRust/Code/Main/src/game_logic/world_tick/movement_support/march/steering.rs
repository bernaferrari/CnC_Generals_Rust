//! Choose speed and bearing from the entry pose. Wheeled reverse flags
//! are latched before probing the road, even on a pivot-only frame.
use super::*;
use generals_game_domain::math::PortableMath as _;
use generals_sim::world_rules::MotionRules;

use generals_sim::object::locomotor_motion as motion;

pub(super) struct SteeringContext<'a> {
    pub(super) grid: &'a crate::game_logic::PathfindingGrid,
    pub(super) mode: GameMode,
    pub(super) rules: MotionRules,
    pub(super) frame: u32,
}

impl MarchAim {
    pub(super) fn steering(
        &self,
        obj: &mut Object,
        goal: &MarchGoal,
        approach: Approach,
        context: SteeringContext<'_>,
    ) -> Steering {
        let SteeringContext { rules, frame, .. } = context;
        let Approach {
            rates,
            speed,
            on_path_dist,
            ..
        } = approach;
        let allow_2d_motive = goal.allow_2d_motive;
        // Infantry wander changes the forward axis. Sample before turning.
        let legs_forward_speed = (allow_2d_motive
            && obj.motion.locomotor.loco_appearance == LocomotorAppearance::LegsTwo)
            .then(|| obj.forward_speed_2d());
        let (current_angle, mut desired_angle) =
            self.bearing(obj, goal, &approach, legs_forward_speed, rules);
        let mut delta = desired_angle - current_angle;
        while delta > std::f32::consts::PI {
            delta -= std::f32::consts::TAU;
        }
        while delta < -std::f32::consts::PI {
            delta += std::f32::consts::TAU;
        }
        let back_into_post = self.should_back_into_post(obj, goal.dt, &approach, delta, &context);
        if back_into_post {
            delta -= std::f32::consts::PI.copysign(delta);
            desired_angle = current_angle + delta;
        }
        let speed = self.turn_speed(obj, goal, speed, delta, back_into_post, rules);
        let wheeled = matches!(
            obj.motion.locomotor.loco_appearance,
            LocomotorAppearance::WheelsFour | LocomotorAppearance::Motorcycle
        );
        let mut plan = DrivePlan {
            rates,
            speed,
            desired_angle,
            current_angle,
            legs_forward_speed,
            back_into_post,
            wheeled,
            reverse_aim: None,
            // Climber descent already set the reverse flag during approach.
            move_backwards: obj.motion.locomotor.loco_appearance == LocomotorAppearance::Climber
                && obj.motion.locomotor.moving_backwards,
            slide_goal_speed: speed,
        };
        if wheeled
            && plan.wheels_require_pivot(obj, self, delta, on_path_dist, allow_2d_motive, &context)
        {
            return Steering::Pivot;
        }
        // Slide reach depends on speed before approach braking. Departure
        // after pad clearance also caps the last few metres of a short hop.
        let mut speed = plan.speed;
        if let Some(slide) = self.departure {
            speed = (speed * slide.speed_fraction).min(self.dist * 1.5);
        }
        plan.slide_goal_speed = speed;
        plan.speed = if allow_2d_motive {
            let mut actual_speed = obj.forward_speed_2d();
            if plan.move_backwards || back_into_post {
                actual_speed = -actual_speed;
            }
            obj.approach_brake_at_rate(on_path_dist, actual_speed, speed, frame, rates.braking)
        } else {
            speed
        };
        Steering::Drive(plan)
    }

    fn bearing(
        &self,
        obj: &mut Object,
        goal: &MarchGoal,
        approach: &Approach,
        legs_forward_speed: Option<f32>,
        rules: MotionRules,
    ) -> (f32, f32) {
        let dt = goal.dt;
        let dist = self.dist;
        let Approach {
            mut desired_angle,
            was_braking,
            ..
        } = *approach;
        // C++ moveTowardsPositionLegs (Locomotor.cpp:1596-1633):
        // wander runs only for admitted two-leg motive movement,
        // after the blocked, airborne and downhill gates. Preserve
        // phase on skipped frames, including its direction flag.
        if let Some(forward_speed) = legs_forward_speed
            && obj.motion.locomotor.wander_width_factor != 0.0
        {
            // Wander advances with distance travelled this tick.
            let actual = forward_speed * dt;
            desired_angle += obj.tick_wander_angle_offset(actual);
        }
        let current_angle = obj.get_orientation();
        // The final braking step already moves toward the exact goal.
        // Turning the hull around that point also changes its contact
        // normal and can chase a neighbour's correction in a tight circle.
        if rules.enhanced()
            && was_braking
            && obj.motion.locomotor.loco_appearance == LocomotorAppearance::Treads
            && goal.angle_position_goal.is_none()
            && !obj.movement.has_next_path_node()
            && obj.physical_velocity().length_squared() <= 1.
            && dist < obj.geometry_info().minor_radius
        {
            desired_angle = current_angle;
        }
        (current_angle, desired_angle)
    }

    fn should_back_into_post(
        &self,
        obj: &Object,
        dt: f32,
        approach: &Approach,
        delta: f32,
        context: &SteeringContext<'_>,
    ) -> bool {
        let SteeringContext { mode, rules, .. } = *context;
        let dist = self.dist;
        let on_path_dist = approach.on_path_dist;
        let braking = approach.rates.braking;
        // Back up for short corrections behind the vehicle. Only the
        // local drive direction changes, never the route.
        (mode == GameMode::Shell || rules.enhanced())
            && obj.motion.locomotor.loco_appearance == LocomotorAppearance::Treads
            && obj.motion.locomotor.turn_pivot_offset == 0.0
            && !obj.motion.locomotor.ultra_accurate
            && dist
                <= 2.0
                    * obj.geometry_info().major_radius.max(
                        if rules.enhanced() && on_path_dist <= backing_reach(obj, rules, delta) {
                            on_path_dist
                        } else {
                            0.
                        },
                    )
            && {
                // A residual drift that can stop in one tick should not
                // force a U-turn when the next parking goal is behind us.
                let stop_speed = if rules.enhanced() {
                    (braking * dt).max(0.01)
                } else {
                    0.01
                };
                let velocity = obj.physical_velocity();
                if velocity.x.p_hypot(velocity.z) < stop_speed {
                    delta.abs() > 2.0 * std::f32::consts::FRAC_PI_3
                } else {
                    obj.forward_speed_2d() < 0.0 && delta.abs() > std::f32::consts::FRAC_PI_2
                }
            }
    }

    fn turn_speed(
        &self,
        obj: &Object,
        goal: &MarchGoal,
        mut speed: f32,
        delta: f32,
        back_into_post: bool,
        rules: MotionRules,
    ) -> f32 {
        let dt = goal.dt;
        let MarchAim {
            flat_target, dist, ..
        } = *self;
        // C++ moveTowardsPositionTreads rotates the pivot FIRST
        // (Locomotor.cpp:1164): relAngle is measured from the turn
        // pivot and the tight-turn dx/dy are sampled from the
        // POST-rotation center. Legs and climbers keep center-based
        // pre-rotation facts (Locomotor.cpp:1612-1631, 1753-1767).
        // Zero TurnPivotOffset (or braking) never moves the center
        // and measures from the center, so those units keep the
        // existing facts bit-for-bit.
        let pivot_moves_center = matches!(obj.motion.locomotor.loco_appearance, LocomotorAppearance::Treads)
            && obj.motion.locomotor.turn_pivot_offset != 0.0
            && !obj.motion.locomotor.is_braking;
        let (scaled_delta, scaled_dist) = if pivot_moves_center {
            let max_turn = obj.march_turn_rate(rules) * dt;
            let (rel_angle, post_center) =
                obj.plan_treads_rotate_first_facts(flat_target, max_turn);
            let dx = post_center.x - flat_target.x;
            let dz = post_center.y - flat_target.z;
            (rel_angle, (dx * dx + dz * dz).sqrt())
        } else {
            (delta, dist)
        };
        // C++ moveTowardsPositionTreads/Legs/Climb angleCoeff
        // (Locomotor.cpp:1170-1180, 1638-1646, 1760-1767).
        let curving = rules.enhanced()
            && obj.motion.locomotor.loco_appearance == LocomotorAppearance::Treads
            && !obj.motion.locomotor.ultra_accurate
            && goal.angle_position_goal.is_none();
        if curving && back_into_post {
            speed *= BACKING;
        }
        if curving {
            // Plan the arc with the sustained turn rate. Using the first
            // tick of angular acceleration here brakes a convoy on each
            // small correction and bunches it against oncoming traffic.
            let turn = obj.march_turn_rate(rules) * obj.swing(rules, scaled_delta);
            curve_speed(speed, scaled_delta, scaled_dist, turn)
        } else {
            motion::evaluate_turn_scaled_speed(
                obj.motion.locomotor.loco_appearance,
                speed,
                scaled_delta,
                scaled_dist,
                if back_into_post {
                    -obj.forward_speed_2d()
                } else {
                    obj.forward_speed_2d()
                },
            )
        }
    }
}

impl DrivePlan {
    fn wheels_require_pivot(
        &mut self,
        obj: &mut Object,
        aim: &MarchAim,
        mut delta: f32,
        on_path_dist: f32,
        allow_2d_motive: bool,
        context: &SteeringContext<'_>,
    ) -> bool {
        let MarchAim {
            current_pos,
            flat_target,
            ..
        } = *aim;
        let SteeringContext { grid, rules, .. } = *context;
        let Self {
            current_angle,
            desired_angle,
            speed,
            ..
        } = *self;
        // C++ Locomotor.cpp:1292-1323 reverse / 3pt + turn-speed cap.
        let velocity = obj.physical_velocity();
        let actual_stopped = velocity.x.abs() < 1e-4 && velocity.z.abs() < 1e-4;
        let major = if (*obj.geometry_info()).authored {
            (*obj.geometry_info()).major_radius
        } else {
            obj.display.selection_radius.max(1.0)
        };
        let reverse = motion::evaluate_wheeled_reverse(motion::WheeledReverseFacts {
            current_angle,
            desired_angle,
            angle_delta: delta,
            on_path_dist,
            major_radius: major,
            can_move_backward: obj.can_move_backward(),
            actual_stopped,
            moving_backwards: obj.motion.locomotor.moving_backwards,
            doing_three_point_turn: obj.motion.locomotor.doing_three_point_turn,
        });
        obj.motion.locomotor.moving_backwards = reverse.moving_backwards;
        obj.motion.locomotor.doing_three_point_turn = reverse.doing_three_point_turn;
        self.move_backwards = reverse.move_backwards;
        self.desired_angle = reverse.desired_angle;
        delta = reverse.angle_delta;
        if reverse.use_reverse_aim {
            // Speed cap uses center heading + pi
            // (Locomotor.cpp:1277, :1309). The reflected
            // point is only the later pivot rotate.
            self.reverse_aim = Some(Vec3::new(
                current_pos.x - (flat_target.x - current_pos.x),
                current_pos.y,
                current_pos.z - (flat_target.z - current_pos.z),
            ));
        }
        // Nose against a wall there is no room to roll through the turn, and
        // without rolling wheels do not turn: come round on the spot. Who
        // merely waits his turn in traffic would swing into his neighbor.
        let jammed = if obj.work.on_supply_run { 60 } else { 300 };
        if rules.enhanced() && allow_2d_motive && delta.abs() > 0.2 && obj.motion.blocking.standstill.1 > jammed {
            return true;
        }
        // C++ Locomotor.cpp:1316-1323 SMALL_TURN cap on
        // desiredSpeed BEFORE approach-brake (:1393-1430).
        // Once IS_BRAKING latches, goalSpeed is actual-braking
        // and must not recap to turnSpeed.
        let turn_speed = obj.wheeled_turn_speed_floor_for(rules);
        self.speed = if rules.enhanced() {
            // Ease out of a bend without switching between cruise and
            // minimum speed on either side of a single angle threshold.
            let t = (delta.abs() / std::f32::consts::FRAC_PI_4).min(1.);
            speed - (speed - turn_speed).max(0.) * t * t * (3. - 2. * t)
        } else {
            motion::evaluate_wheeled_turn_speed_cap(speed, turn_speed, delta)
        };
        // C++ Locomotor.cpp:1340-1389 — 15° half-second
        // validMovementTerrain probe. Rotate-only + zero
        // motive when the projected arc is impassable.
        let frames = generals_sim::time::LOGIC_FRAMES_PER_SECOND;
        let mut actual = obj.forward_speed_2d();
        if self.move_backwards {
            actual = -actual;
        }
        let loco_pos = Vec3::new(current_pos.x, -current_pos.z, current_pos.y);
        let surfaces = obj.ground_surfaces();

        motion::wheels_look_ahead_blocked(
            loco_pos,
            current_angle,
            delta,
            self.speed / frames,
            actual / frames,
            turn_speed / frames,
            obj.march_turn_rate(rules) / frames,
            |pos| {
                let host = Vec3::new(pos.x, pos.z, -pos.y);
                valid_movement_terrain_at(grid, surfaces, host, obj.motion.pathfind_layer)
            },
        )
    }
}

/// Share of its speed a tracked hull reaches in reverse.
const BACKING: f32 = 0.6;

/// Up to this far a tracked hull is there sooner in reverse than after
/// turning round. Zero if the way does not lead backwards.
fn backing_reach(obj: &Object, rules: MotionRules, delta: f32) -> f32 {
    let turn = obj.march_turn_rate(rules) * obj.swing(rules, delta);
    if turn <= 0. || delta.abs() < std::f32::consts::FRAC_PI_2 {
        return 0.;
    }
    (BACKING / (1. - BACKING) * obj.march_speed(rules) * delta.abs() / turn).min(60.)
}

/// A tracked hull takes a bend in an arc: it slows with the angle, and never
/// goes so fast that its turning circle leaves the goal inside.
fn curve_speed(speed: f32, delta: f32, dist: f32, turn: f32) -> f32 {
    let left = delta.abs();
    let t = ((left - 0.25) / 1.25).clamp(0., 1.);
    let eased = speed * (1. - t * t * (3. - 2. * t));
    let sine = left.min(std::f32::consts::FRAC_PI_2).p_sin();
    if sine < 0.05 {
        eased
    } else {
        eased.min(turn * dist / (2. * sine))
    }
}
