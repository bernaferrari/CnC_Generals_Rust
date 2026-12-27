//! Appearance-specific locomotor movement decisions owned by the simulation.
//!
//! C++ authority: `Locomotor::locoUpdate_moveTowardsPosition` and the
//! appearance movers in Locomotor.cpp:932-1138, 1144-1498, 1594-1808, and
//! 2326-2404. The functions here own arithmetic, latches, timers, and reverse
//! decisions. Hosts supply object, terrain, and path facts lazily and execute
//! rotation, physics forces, position integration, model bits, audio, and
//! path/storage effects.

use generals_game_domain::math::PortableMath as _;
use super::locomotor_definition::LocomotorAppearance;
use crate::pathfinding::PATHFIND_CELL_SIZE_F;
use game_engine::common::game_common::LOGICFRAMES_PER_SECOND;
use glam::Vec3;

const MAX_BRAKING_FACTOR: f32 = 5.0;
const DONUT_TIME_DELAY_SECONDS: f32 = 2.5;

impl LocomotorAppearance {
    pub fn is_wheeled(self) -> bool {
        matches!(self, Self::WheelsFour | Self::Motorcycle)
    }

    fn turn_scaled(self) -> bool {
        matches!(self, Self::Treads | Self::LegsTwo | Self::Climber)
    }
}

fn normalize_angle_delta(mut delta: f32) -> f32 {
    while delta > std::f32::consts::PI {
        delta -= std::f32::consts::TAU;
    }
    while delta < -std::f32::consts::PI {
        delta += std::f32::consts::TAU;
    }
    delta
}

/// C++ Locomotor.cpp:62-73 calcSlowDownDist. Inputs and result are in the
/// caller's current unit system; shipped Main passes per-frame values.
pub fn calc_slow_down_dist(cur_speed: f32, desired_speed: f32, max_braking: f32) -> f32 {
    let delta = cur_speed - desired_speed;
    if delta <= 0.0 {
        return 0.0;
    }
    let dist = (delta * delta / max_braking.abs().max(1.0e-6)) * 0.5;
    dist * 1.05
}

/// Far-from-goal IS_BRAKING clear in Locomotor.cpp:941-946. This decision is
/// independent of NO_SLOW_DOWN_AS_APPROACHING_DEST.
pub fn evaluate_far_braking_clear(on_path_dist: f32, max_speed: f32, braking: f32) -> bool {
    let braking = braking.abs();
    if braking == 0.0 {
        return false;
    }
    let dist_to_stop = (max_speed / braking) * max_speed / 2.0;
    on_path_dist > PATHFIND_CELL_SIZE_F && on_path_dist > dist_to_stop
}

/// C++ moveTowardsPositionLegs downhill-only refusal (Locomotor.cpp:1596-1598):
/// strict `position.z < goalPos.z` with no epsilon. A constant offset is not
/// hysteresis and only lets downhill-only infantry creep uphill on shallow segments.
pub fn evaluate_downhill_only_blocks(downhill_only: bool, current_y: f32, goal_y: f32) -> bool {
    downhill_only && current_y < goal_y
}

/// Mutable CLIMBING/MOVING_BACKWARDS continuation from
/// Locomotor.cpp:1704-1739. `ground_ahead_y` is sampled by the host one world
/// unit toward the goal; this function performs no terrain lookup.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClimberContinuation {
    pub is_climbing: bool,
    pub moving_backwards: bool,
}

pub fn evaluate_climber_continuation(
    current: Vec3,
    goal: Vec3,
    ground_ahead_y: f32,
    was_climbing: bool,
) -> ClimberContinuation {
    let dz = current.y - goal.y;
    let mut is_climbing = was_climbing;
    if dz * dz > PATHFIND_CELL_SIZE_F * PATHFIND_CELL_SIZE_F {
        is_climbing = true;
    }
    if dz.abs() < 1.0 {
        is_climbing = false;
    }
    let moving_backwards = is_climbing && ground_ahead_y < current.y - 0.1;
    ClimberContinuation {
        is_climbing,
        moving_backwards,
    }
}

/// C++ climb slope divisor in Locomotor.cpp:1731-1737.
pub fn evaluate_climber_slope_speed_scale(
    is_climbing: bool,
    current_y: f32,
    ground_ahead_y: f32,
) -> f32 {
    if !is_climbing {
        return 1.0;
    }
    let mut ground_slope = (ground_ahead_y - current_y).abs();
    if ground_slope < 1.0 {
        ground_slope = 1.0;
    }
    if ground_slope > 1.0 {
        1.0 / (ground_slope * 4.0)
    } else {
        1.0
    }
}

/// Angle-coefficient speed modulation shared by treads, legs, and climbers
/// (Locomotor.cpp:1170-1192, 1638-1646, 1760-1767), including the treads
/// near-goal tight-turn override. Other appearances are unchanged.
pub fn evaluate_turn_scaled_speed(
    appearance: LocomotorAppearance,
    speed: f32,
    angle_delta: f32,
    horizontal_dist: f32,
    forward_speed: f32,
) -> f32 {
    if !appearance.turn_scaled() {
        return speed;
    }
    let mut angle_coeff = angle_delta.abs() / std::f32::consts::FRAC_PI_4;
    if angle_coeff > 1.0 {
        angle_coeff = 1.0;
    }
    let mut scaled = (1.0 - angle_coeff) * speed;
    if appearance == LocomotorAppearance::Treads
        && horizontal_dist < 2.0 * PATHFIND_CELL_SIZE_F
        && angle_coeff > 0.05
    {
        scaled = forward_speed * 0.6;
    }
    scaled
}

/// Inputs to the wheeled reverse/three-point-turn continuation in
/// Locomotor.cpp:1292-1313.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WheeledReverseFacts {
    pub current_angle: f32,
    pub desired_angle: f32,
    pub angle_delta: f32,
    pub on_path_dist: f32,
    pub major_radius: f32,
    pub can_move_backward: bool,
    /// Host fact: horizontal velocity is effectively zero this frame.
    pub actual_stopped: bool,
    pub moving_backwards: bool,
    pub doing_three_point_turn: bool,
}

/// Updated continuation. `use_reverse_aim` selects the reflected pivot target
/// only for the nearby reverse arm; far three-point turns keep the original.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WheeledReverseDecision {
    pub moving_backwards: bool,
    pub doing_three_point_turn: bool,
    pub move_backwards: bool,
    pub desired_angle: f32,
    pub angle_delta: f32,
    pub use_reverse_aim: bool,
}

pub fn evaluate_wheeled_reverse(facts: WheeledReverseFacts) -> WheeledReverseDecision {
    let mut moving_backwards = facts.moving_backwards;
    let mut doing_three_point_turn = facts.doing_three_point_turn;
    let mut move_backwards = false;
    let mut desired_angle = facts.desired_angle;
    let mut angle_delta = facts.angle_delta;
    let mut use_reverse_aim = false;

    if facts.actual_stopped {
        moving_backwards = false;
        if facts.can_move_backward && angle_delta.abs() > std::f32::consts::FRAC_PI_2 {
            moving_backwards = true;
            doing_three_point_turn = facts.on_path_dist > 5.0 * facts.major_radius;
        }
    }
    if moving_backwards {
        if angle_delta.abs() < std::f32::consts::FRAC_PI_2 {
            moving_backwards = false;
        } else {
            move_backwards = true;
            doing_three_point_turn = facts.on_path_dist > 5.0 * facts.major_radius;
            if !doing_three_point_turn {
                use_reverse_aim = true;
                desired_angle += std::f32::consts::PI;
                angle_delta = normalize_angle_delta(desired_angle - facts.current_angle);
            }
        }
    }

    WheeledReverseDecision {
        moving_backwards,
        doing_three_point_turn,
        move_backwards,
        desired_angle,
        angle_delta,
        use_reverse_aim,
    }
}

/// SMALL_TURN speed cap in Locomotor.cpp:1316-1323.
pub fn evaluate_wheeled_turn_speed_cap(speed: f32, turn_speed: f32, angle_delta: f32) -> f32 {
    if angle_delta.abs() > std::f32::consts::PI / 20.0 && speed > turn_speed {
        turn_speed
    } else {
        speed
    }
}

/// C++ moveTowardsPositionWheels look-ahead (Locomotor.cpp:1340-1389). The
/// coordinate system is the caller's C++-shaped fact space; hosts adapt their
/// world axes at the boundary. `is_valid` is invoked only for the projected
/// half and full points, matching the original probe order.
#[allow(clippy::too_many_arguments)]
pub fn wheels_look_ahead_blocked(
    current_pos: Vec3,
    orientation: f32,
    rel_angle: f32,
    goal_speed: f32,
    actual_speed: f32,
    turn_speed: f32,
    max_turn_rate: f32,
    mut is_valid: impl FnMut(Vec3) -> bool,
) -> bool {
    const FIFTEEN_DEGREES: f32 = std::f32::consts::PI / 12.0;
    if rel_angle.abs() <= FIFTEEN_DEGREES {
        return false;
    }
    let project_frames = LOGICFRAMES_PER_SECOND as f32 / 2.0;
    let distance = project_frames * (goal_speed + actual_speed) / 2.0;
    let mut turn_factor = if turn_speed > 0.0 {
        ((goal_speed + actual_speed) / 2.0) / turn_speed
    } else {
        1.0
    };
    if turn_factor > 1.0 {
        turn_factor = 1.0;
    }
    let turn_amount = project_frames * turn_factor * max_turn_rate / 4.0;
    let mut target_angle = orientation;
    if rel_angle < 0.0 {
        target_angle -= turn_amount;
    } else {
        target_angle += turn_amount;
    }
    let offset_x = target_angle.p_cos() * distance;
    let offset_y = target_angle.p_sin() * distance;
    let next_pos = Vec3::new(
        current_pos.x + offset_x,
        current_pos.y + offset_y,
        current_pos.z,
    );
    let half_pos = Vec3::new(
        current_pos.x + offset_x / 2.0,
        current_pos.y + offset_y / 2.0,
        current_pos.z,
    );
    !is_valid(half_pos) || !is_valid(next_pos)
}

/// Inputs to the shipped appearance approach-brake continuation. Main passes
/// speeds in units/second and this function reconstructs the original frame
/// arithmetic in the same order as the validated host adaptation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ApproachBrakeFacts {
    pub appearance: LocomotorAppearance,
    pub on_path_dist: f32,
    pub actual_speed: f32,
    pub desired_speed: f32,
    pub logic_frame: u32,
    pub is_braking: bool,
    pub braking_factor: f32,
    pub donut_timer: u32,
    pub no_slow_down_as_approaching_dest: bool,
    pub min_speed: f32,
    pub braking: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ApproachBrakeDecision {
    pub goal_speed: f32,
    pub is_braking: bool,
    pub braking_factor: f32,
    pub donut_timer: u32,
}

pub fn evaluate_approach_brake(facts: ApproachBrakeFacts) -> ApproachBrakeDecision {
    let frames = LOGICFRAMES_PER_SECOND as f32;
    let donut_time_frames = DONUT_TIME_DELAY_SECONDS * frames;
    let donut_distance = 4.0 * PATHFIND_CELL_SIZE_F;
    let cell = PATHFIND_CELL_SIZE_F;
    let mut is_braking = facts.is_braking;
    let mut braking_factor = facts.braking_factor;
    let mut donut_timer = facts.donut_timer;

    if facts.appearance == LocomotorAppearance::Wings {
        is_braking = false;
    }
    let actual_frame_speed = facts.actual_speed / frames;
    // Braking is a rate, regardless of the sign retained from the INI.
    let braking = facts.braking.abs() / frames / frames;
    let mut goal_speed = facts.desired_speed;

    match facts.appearance {
        LocomotorAppearance::Treads => {
            let slow_down_time = if actual_frame_speed == 0. { 0. } else { actual_frame_speed / braking };
            let slow_down_dist = (actual_frame_speed / 1.5) * slow_down_time;
            if facts.on_path_dist < slow_down_dist
                && !is_braking
                && !facts.no_slow_down_as_approaching_dest
            {
                is_braking = true;
                braking_factor = 1.1;
            }
            if facts.on_path_dist > cell
                && f64::from(facts.on_path_dist) > 2.0 * f64::from(slow_down_dist)
            {
                is_braking = false;
            }
            if is_braking {
                // A stopped tread at its destination has no remaining speed
                // to shed. Keep a neutral factor for the next order.
                braking_factor = if slow_down_dist == 0. && facts.on_path_dist == 0. {
                    1.
                } else {
                    let ratio = slow_down_dist / facts.on_path_dist;
                    (ratio * ratio).min(MAX_BRAKING_FACTOR)
                };
                if slow_down_dist > facts.on_path_dist {
                    let mut frame_goal = actual_frame_speed - braking;
                    if frame_goal < 0.0 {
                        frame_goal = 0.0;
                    }
                    goal_speed = frame_goal * frames;
                } else if slow_down_dist > facts.on_path_dist * 0.75 {
                    let mut frame_goal = actual_frame_speed - braking / 2.0;
                    if frame_goal < 0.0 {
                        frame_goal = 0.0;
                    }
                    goal_speed = frame_goal * frames;
                } else {
                    goal_speed = facts.actual_speed;
                }
            }
        }
        LocomotorAppearance::WheelsFour | LocomotorAppearance::Motorcycle => {
            let slow_down_time = if actual_frame_speed == 0. { 1. } else { actual_frame_speed / braking + 1. };
            let slow_down_dist = (actual_frame_speed / 1.5) * slow_down_time + actual_frame_speed;
            let mut effective = slow_down_dist;
            if effective < cell {
                effective = cell;
            }
            if facts.on_path_dist < effective
                && !is_braking
                && !facts.no_slow_down_as_approaching_dest
            {
                is_braking = true;
                braking_factor = 1.1;
            }
            if facts.on_path_dist > cell
                && f64::from(facts.on_path_dist) > 2.0 * f64::from(slow_down_dist)
            {
                is_braking = false;
            }
            if donut_timer == u32::MAX {
                donut_timer = (facts.logic_frame as f32 + donut_time_frames) as u32;
            }
            if facts.on_path_dist > donut_distance {
                donut_timer = (facts.logic_frame as f32 + donut_time_frames) as u32;
            } else if donut_timer < facts.logic_frame {
                is_braking = true;
            }
            if is_braking {
                // C++ Locomotor.cpp:1415-1420 computes & clamps brakingFactor then unconditionally
                // overwrites it with 1.0 immediately afterward.
                braking_factor = 1.0;
                if slow_down_dist > facts.on_path_dist {
                    let mut frame_goal = actual_frame_speed - braking;
                    if frame_goal < 0.0 {
                        frame_goal = 0.0;
                    }
                    goal_speed = frame_goal * frames;
                } else if slow_down_dist > facts.on_path_dist * 0.75 {
                    let mut frame_goal = actual_frame_speed - braking / 2.0;
                    if frame_goal < 0.0 {
                        frame_goal = 0.0;
                    }
                    goal_speed = frame_goal * frames;
                } else {
                    goal_speed = facts.actual_speed;
                }
            }
        }
        _ => {
            if !facts.no_slow_down_as_approaching_dest {
                let slow =
                    calc_slow_down_dist(actual_frame_speed, facts.min_speed / frames, braking);
                if facts.on_path_dist < slow {
                    goal_speed = facts.min_speed;
                }
            }
        }
    }

    ApproachBrakeDecision {
        goal_speed,
        is_braking,
        braking_factor,
        donut_timer,
    }
}

/// ULTRA_ACCURATE close slide admission in Locomotor.cpp:2344-2361. The
/// positions use the C++ ground-plane convention: X/Y horizontal, Z vertical.
pub fn evaluate_ultra_accurate_slide(
    appearance: LocomotorAppearance,
    ultra_accurate: bool,
    slide_factor: f32,
    slide_goal_speed: f32,
    current: Vec3,
    target: Vec3,
) -> bool {
    if !matches!(
        appearance,
        LocomotorAppearance::Other | LocomotorAppearance::Hover
    ) || !ultra_accurate
        || slide_factor <= 0.0
    {
        return false;
    }
    let frames = LOGICFRAMES_PER_SECOND as f32;
    let slide_thresh = (slide_goal_speed / frames) * slide_factor;
    (target.x - current.x).abs() <= slide_thresh && (target.y - current.y).abs() <= slide_thresh
}

/// Scalar force step shared by the 2D appearance movers. The host multiplies
/// the returned scalar by its selected force direction and mutates velocity.
/// Inputs use host units/second; `dt` is seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LocomotorForceFacts {
    pub appearance: LocomotorAppearance,
    pub signed_goal_speed: f32,
    pub forward_speed: f32,
    pub acceleration: f32,
    pub braking: f32,
    pub braking_factor: f32,
    pub move_backwards: bool,
    pub dt: f32,
}

pub fn evaluate_locomotor_force_step(facts: LocomotorForceFacts) -> f32 {
    let speed_delta = facts.signed_goal_speed - facts.forward_speed;
    if speed_delta == 0.0 {
        return 0.0;
    }
    let brake_accel = if matches!(
        facts.appearance,
        LocomotorAppearance::Treads
            | LocomotorAppearance::WheelsFour
            | LocomotorAppearance::Motorcycle
    ) {
        facts.braking_factor * facts.braking
    } else {
        facts.braking
    };
    let reverse_rate = facts.move_backwards
        && (facts.appearance.is_wheeled()
            || facts.appearance == LocomotorAppearance::Climber);
    let speeding_up = if reverse_rate {
        speed_delta < 0.0
    } else {
        speed_delta > 0.0
    };
    let rate = if speeding_up {
        facts.acceleration
    } else {
        brake_accel
    };
    // Direction comes from the signed speed gap. A negative braking
    // coefficient must not add speed to a vehicle already above its goal.
    let step = rate.abs() * facts.dt;
    if step > speed_delta.abs() {
        speed_delta
    } else if speed_delta > 0.0 {
        step
    } else {
        -step
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approach(appearance: LocomotorAppearance) -> ApproachBrakeFacts {
        ApproachBrakeFacts {
            appearance,
            on_path_dist: 100.0,
            actual_speed: 30.0,
            desired_speed: 30.0,
            logic_frame: 90,
            is_braking: false,
            braking_factor: 1.0,
            donut_timer: u32::MAX,
            no_slow_down_as_approaching_dest: false,
            min_speed: 3.0,
            braking: 30.0,
        }
    }

    #[test]
    fn far_braking_clear_matches_half_speed_distance_gate() {
        assert!(evaluate_far_braking_clear(31.0, 30.0, 30.0));
        assert!(evaluate_far_braking_clear(31.0, 30.0, -30.0));
        assert!(!evaluate_far_braking_clear(9.0, 30.0, 30.0));
        assert!(!evaluate_far_braking_clear(31.0, 30.0, 0.0));
    }

    #[test]
    fn downhill_only_blocks_only_uphill_legs_goal() {
        // Strict C++ comparison (Locomotor.cpp:1596-1598): any positive uphill
        // difference blocks, no epsilon.
        assert!(evaluate_downhill_only_blocks(true, 4.0, 5.0));
        assert!(evaluate_downhill_only_blocks(true, 5.0, 5.04));
        assert!(!evaluate_downhill_only_blocks(true, 5.04, 5.0));
        assert!(!evaluate_downhill_only_blocks(true, 5.0, 5.0));
        assert!(!evaluate_downhill_only_blocks(false, 0.0, 100.0));
    }

    #[test]
    fn climber_continuation_latches_unlatches_and_reverses_downhill() {
        let first = evaluate_climber_continuation(
            Vec3::new(0.0, 20.0, 0.0),
            Vec3::new(0.0, 0.0, 0.0),
            5.0,
            false,
        );
        assert!(first.is_climbing);
        assert!(first.moving_backwards);
        assert_eq!(
            evaluate_climber_slope_speed_scale(first.is_climbing, 20.0, 5.0),
            1.0 / 60.0
        );
        let clear = evaluate_climber_continuation(
            Vec3::new(0.0, 20.0, 0.0),
            Vec3::new(0.0, 19.5, 0.0),
            25.0,
            first.is_climbing,
        );
        assert!(!clear.is_climbing);
        assert!(!clear.moving_backwards);
    }

    #[test]
    fn turn_scaling_caps_coefficient_and_treads_uses_tight_turn_override() {
        assert_eq!(
            evaluate_turn_scaled_speed(
                LocomotorAppearance::LegsTwo,
                30.0,
                std::f32::consts::PI,
                100.0,
                10.0
            ),
            0.0
        );
        assert_eq!(
            evaluate_turn_scaled_speed(LocomotorAppearance::Treads, 30.0, 0.2, 5.0, 10.0),
            6.0
        );
        assert_eq!(
            evaluate_turn_scaled_speed(
                LocomotorAppearance::WheelsFour,
                30.0,
                std::f32::consts::PI,
                5.0,
                10.0
            ),
            30.0
        );
    }

    #[test]
    fn wheeled_reverse_latches_and_nearby_reverse_rotates_goal_by_pi() {
        let facts = WheeledReverseFacts {
            current_angle: 0.0,
            desired_angle: std::f32::consts::PI,
            angle_delta: std::f32::consts::PI,
            on_path_dist: 10.0,
            major_radius: 4.0,
            can_move_backward: true,
            actual_stopped: true,
            moving_backwards: false,
            doing_three_point_turn: false,
        };
        let decision = evaluate_wheeled_reverse(facts);
        assert!(decision.move_backwards);
        assert!(!decision.doing_three_point_turn);
        assert!(decision.use_reverse_aim);
        assert_eq!(decision.desired_angle, std::f32::consts::TAU);
        assert_eq!(decision.angle_delta, 0.0);
    }

    #[test]
    fn wheeled_reverse_far_goal_is_three_point_turn_without_reverse_aim() {
        let mut facts = WheeledReverseFacts {
            current_angle: 0.0,
            desired_angle: std::f32::consts::PI,
            angle_delta: std::f32::consts::PI,
            on_path_dist: 100.0,
            major_radius: 4.0,
            can_move_backward: true,
            actual_stopped: true,
            moving_backwards: false,
            doing_three_point_turn: false,
        };
        let decision = evaluate_wheeled_reverse(facts);
        assert!(decision.doing_three_point_turn);
        assert!(!decision.use_reverse_aim);
        facts.actual_stopped = false;
        facts.moving_backwards = true;
        facts.doing_three_point_turn = true;
        assert!(evaluate_wheeled_reverse(facts).doing_three_point_turn);
    }

    #[test]
    fn lookahead_probes_half_point_first_and_blocks_on_invalid() {
        let mut probes = Vec::new();
        assert!(wheels_look_ahead_blocked(
            Vec3::ZERO,
            0.0,
            1.0,
            10.0,
            10.0,
            10.0,
            0.2,
            |pos| {
                probes.push(pos);
                false
            }
        ));
        assert_eq!(probes.len(), 1);
        assert!(!wheels_look_ahead_blocked(
            Vec3::ZERO,
            0.0,
            0.1,
            10.0,
            10.0,
            10.0,
            0.2,
            |_| false
        ));
    }

    #[test]
    fn treads_approach_brake_latches_squares_factor_and_slows_in_frames() {
        let mut facts = approach(LocomotorAppearance::Treads);
        facts.on_path_dist = 2.0;
        facts.actual_speed = 600.0;
        facts.desired_speed = 600.0;
        let decision = evaluate_approach_brake(facts);
        assert!(decision.is_braking);
        assert!(decision.braking_factor > 1.0);
        assert!(decision.goal_speed < facts.actual_speed);
    }

    #[test]
    fn wheels_approach_overwrites_factor_and_donut_timer() {
        let mut facts = approach(LocomotorAppearance::WheelsFour);
        facts.on_path_dist = 5.0;
        facts.actual_speed = 300.0;
        let decision = evaluate_approach_brake(facts);
        assert!(decision.is_braking);
        assert_eq!(decision.braking_factor, 1.0);
        assert_ne!(decision.donut_timer, u32::MAX);
    }

    #[test]
    fn other_approach_floors_to_min_speed_without_latching_braking() {
        let mut facts = approach(LocomotorAppearance::Other);
        facts.on_path_dist = 0.1;
        facts.actual_speed = 300.0;
        let decision = evaluate_approach_brake(facts);
        assert_eq!(decision.goal_speed, facts.min_speed);
        assert!(!decision.is_braking);
    }

    #[test]
    fn ultra_slide_requires_other_or_hover_and_axis_thresholds() {
        assert!(evaluate_ultra_accurate_slide(
            LocomotorAppearance::Hover,
            true,
            3.0,
            30.0,
            Vec3::ZERO,
            Vec3::new(2.9, -2.9, 100.0),
        ));
        assert!(!evaluate_ultra_accurate_slide(
            LocomotorAppearance::Hover,
            true,
            3.0,
            30.0,
            Vec3::ZERO,
            Vec3::new(1.0, 3.1, 0.0),
        ));
        assert!(!evaluate_ultra_accurate_slide(
            LocomotorAppearance::Treads,
            true,
            3.0,
            30.0,
            Vec3::ZERO,
            Vec3::new(1.0, 0.0, 1.0),
        ));
    }

    #[test]
    fn braking_always_closes_the_speed_gap_in_both_gears() {
        for (reverse, sign) in [(false, 1.), (true, -1.)] {
            for rate in [0., 450., -450., 900., -900., 1800., -1800.] {
                let facts = LocomotorForceFacts {
                    appearance: LocomotorAppearance::WheelsFour,
                    signed_goal_speed: sign * 60.,
                    forward_speed: sign * 90.,
                    acceleration: 30.,
                    braking: rate,
                    braking_factor: 1.,
                    move_backwards: reverse,
                    dt: 1. / 30.,
                };
                let change = evaluate_locomotor_force_step(facts);
                let expected = -sign * (rate.abs() / 30.).min(30.);
                assert!((change - expected).abs() < 2e-6, "{rate}, reverse={reverse}");
                let speed = (facts.forward_speed + change).abs();
                assert!((60. ..=90.).contains(&speed));
            }
        }
    }

    #[test]
    fn force_step_caps_rate_at_speed_delta_and_reverse_uses_negative_accel() {
        let facts = LocomotorForceFacts {
            appearance: LocomotorAppearance::WheelsFour,
            signed_goal_speed: -30.0,
            forward_speed: 0.0,
            acceleration: 60.0,
            braking: 90.0,
            braking_factor: 1.0,
            move_backwards: true,
            dt: 1.0 / 30.0,
        };
        assert_eq!(evaluate_locomotor_force_step(facts), -2.0);
        let mut forward = facts;
        forward.signed_goal_speed = 1.0;
        forward.move_backwards = false;
        assert_eq!(evaluate_locomotor_force_step(forward), 1.0);
    }
}
