//! TWO_LEGS samples forward speed before turning, then applies its impulse
//! in the new direction. Exercise the live scheduled step and contact friction.
#[path = "common/physics_friction.rs"]
mod physics_friction;

use game_engine::common::ini::ini_locomotor::LocomotorStore;
use generals_main::game_logic::locomotor_bootstrap::resolve_host_locomotor_binding_from_store;
use generals_main::game_logic::{
    GameLogic, KindOf, LocomotorAppearance, Object, Team, ThingTemplate,
};
use glam::Vec3;

const ORIGINAL: &str = include_str!("fixtures/legs_force_original.txt");
const DT: f32 = 1.0 / 30.0;
const START: Vec3 = Vec3::new(100.0, 0.0, 100.0);

fn scalar(hex: &str) -> f32 {
    f32::from_bits(u32::from_str_radix(hex, 16).unwrap())
}
fn oracle_row(name: &str, lane: &str) -> Vec<&'static str> {
    let row = ORIGINAL
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .find(|r| r.first() == Some(&lane) && r[1] == name)
        .unwrap();
    assert_eq!(row.len(), 30);
    row
}
fn close(actual: f32, expected: f32, tolerance: f32, field: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{field}: {actual} ({:08x}) != {expected} ({:08x})",
        actual.to_bits(),
        expected.to_bits()
    );
}
fn bits(actual: f32, expected: &str, field: &str) {
    assert_eq!(actual.to_bits(), scalar(expected).to_bits(), "{field}");
}
fn host_vector(row: &[&str], first: usize) -> Vec3 {
    Vec3::new(
        scalar(row[first]),
        scalar(row[first + 2]),
        -scalar(row[first + 1]),
    )
}
fn active_guards(object: &Object) {
    assert_eq!(object.motion.locomotor.loco_appearance, LocomotorAppearance::LegsTwo);
    assert!(object.is_kind_of(KindOf::Worker));
    assert!(!object.is_kind_of(KindOf::Infantry) && !object.is_kind_of(KindOf::Vehicle));
    assert!(object.is_mobile() && object.can_move() && object.is_alive());
    assert_eq!(
        (object.active_body_ledger.health.current, object.active_body_ledger.health.maximum),
        (100.0, 100.0)
    );
    assert!(!object.is_disabled() && !object.is_shock_stunned());
    assert!(!object.is_physics_held() && !object.is_freefall_disabled() && !object.is_rappelling());
    assert!(!object.motion.physics_motion.allow_to_fall && !object.motion.physics_motion.is_in_freefall && !object.motion.shock.allow_bounce);
    assert!(object.contained_units().is_empty());
    assert_eq!(object.motion.physics.contained_items_mass, 0.0);
    assert_eq!(object.physics_get_mass(), 1.0);
    assert!(!object.orders.worker_ai_update);
    assert!(
        object.armament.weapon.is_none()
            && object.armament.secondary_weapon.is_none()
            && object.armament.tertiary_weapon.is_none()
    );
    assert!(!object.motion.navigation.waiting_for_path && !object.motion.blocking.is_blocked && !object.motion.blocking.is_blocked_and_stuck);
    assert_eq!(object.motion.blocking.num_frames_blocked, 0);
    assert!(object.movement.path.is_empty() && object.motion.navigation.requested_destination.is_none());
    assert_eq!(object.motion.navigation.path_extra_distance, 0.0);
    assert!(!object.motion.locomotor.moving_backwards && !object.motion.locomotor.doing_three_point_turn && !object.motion.locomotor.ultra_accurate);
    assert!(!object.motion.locomotor.is_braking);
    assert_eq!(object.motion.locomotor.braking_factor, 1.0);
    assert_eq!(object.motion.locomotor.turn_pivot_offset, 0.0);
    assert_eq!(object.motion.locomotor.wander_width_factor, 0.0);
    assert_eq!(object.motion.locomotor.min_speed, 0.0);
    assert_eq!(object.motion.locomotor.group_speed_factor, 1.0);
    assert!(object.motion.blocking.bump_speed_limit >= object.movement.max_speed);
    assert_eq!(object.effective_max_speed(), object.movement.max_speed);
    assert!(object.motion.locomotor.desired_speed >= object.movement.max_speed);
    assert_eq!(object.motion.physics.pending_velocity_change.x, 0.0);
    assert_eq!(object.motion.physics.pending_velocity_change.z, 0.0);
    assert_eq!(object.motion.surface.ground_height, 0.0);
    assert!(!object.height_treats_as_airborne(object.get_position().y));
    assert!(object.motion.collision.collision_interaction.current_overlap.is_none() && object.motion.collision.collision_interaction.previous_overlap.is_none());
    assert!(object.motion.collision.collision_interaction.last_collidee.is_none());
}

fn run_case(name: &str) -> Vec3 {
    let row = oracle_row(name, "host-impulse");
    let raw = oracle_row(name, "raw-frame");
    let (speed, acceleration, braking, turn_rate) = match name {
        "component_cancellation" => (24, 90, 90, 3600),
        "reverse_clamp" => (6, 1800, 90, 3600),
        "turn_snapshot" => (60, 90, 900, 3600),
        "turn_limited" => (60, 90, 900, 450),
        _ => (36, 90, 90, 3600),
    };
    let mut game = GameLogic::new();
    assert_eq!(
        (game.get_frame(), game.host_objects().registered_len()),
        (0, 0)
    );
    // The first measured movement must be due: movement wakes from frame 1.
    let warm = game.update_with_dt(DT);
    assert_eq!((warm.frame, warm.steps_run), (1, 1));
    assert!(!warm.budget_hit);
    assert_eq!(warm.accumulated_time_seconds, 0.0);
    let loco = format!("LegsForceLoco_{name}");
    let unit = format!("LegsForceUnit_{name}");
    let ini = format!(
        "Locomotor {loco}\nSurfaces = GROUND\nSpeed = {speed}\nAcceleration = {acceleration}\nBraking = {braking}\nTurnRate = {turn_rate}\nAppearance = TWO_LEGS\nMinSpeed = 0\nWanderWidthFactor = 0\nZAxisBehavior = NO_Z_MOTIVE_FORCE\nEnd\n"
    );
    let mut store = LocomotorStore::new_owned();
    assert_eq!(store.apply_source(&ini).unwrap(), 1);
    {
        let parsed = store.find_template(&loco).unwrap();
        bits(parsed.max_speed, raw[14], "parsed frame speed");
        bits(parsed.acceleration, raw[15], "parsed frame acceleration");
        bits(parsed.braking, raw[16], "parsed frame braking");
    }
    let binding = resolve_host_locomotor_binding_from_store(&store, &loco).unwrap();
    bits(binding.movement.max_speed, row[14], "bound host speed");
    bits(
        binding.movement.acceleration * DT,
        row[15],
        "bound host acceleration step",
    );
    bits(binding.braking * DT, row[16], "bound host braking step");
    game.admit_locomotor_definitions(store).unwrap();
    let mut template = ThingTemplate::new(&unit);
    template
        .set_health(100.0)
        .add_kind_of(KindOf::Worker)
        .set_locomotor_name(&loco);
    game.definitions.templates.insert(unit.clone(), template);
    let id = game.create_object(&unit, Team::USA, START).unwrap();
    let initial = host_vector(&row, 2);
    let goal = scalar(row[6]);
    let target = Vec3::new(
        START.x + goal.cos() * 1000.0,
        0.0,
        START.z - goal.sin() * 1000.0,
    );
    assert!(game.unit_command_set_orientation(id, scalar(row[5])));
    {
        let object = game.host_object_mut(id).unwrap();
        assert_eq!(object.movement.velocity, Vec3::ZERO);
        assert_eq!(object.motion.physics.pending_velocity_change, Vec3::ZERO);
        assert_eq!(object.movement.max_speed, binding.movement.max_speed);
        assert_eq!(object.movement.acceleration, binding.movement.acceleration);
        assert_eq!(object.motion.locomotor.braking, binding.braking);
        assert_eq!(object.movement.turn_rate, binding.movement.turn_rate);
        object.add_velocity(-object.movement.velocity);
        assert_eq!(object.movement.velocity, Vec3::ZERO);
        object.add_velocity(initial);
        assert_eq!(object.movement.velocity, initial);
    }
    assert!(game.move_object_to(id, target));
    {
        let object = game.host_object(id).unwrap();
        assert_eq!(
            object.movement.velocity, initial,
            "move entry must not scrub velocity"
        );
        assert_eq!(object.movement.target_position, Some(target));
        assert!(object.status.moving);
        active_guards(object);
        close(
            object.get_orientation(),
            scalar(row[5]),
            2.0e-6,
            "entry yaw",
        );
        let direction = object.unit_direction_vector_2d();
        close(direction.x, scalar(row[8]), 2.0e-6, "entry direction X");
        close(direction.y, -scalar(row[9]), 2.0e-6, "entry direction Z");
        let entry = host_vector(&row, 8);
        let projected = initial.dot(entry);
        close(object.forward_speed_2d(), projected, 1.0e-5, "speed along entry heading");
        if name == "component_cancellation" {
            assert_eq!(projected, 0., "purely lateral motion has no forward speed");
        } else {
            assert_eq!(projected.is_sign_negative(), name == "reverse_clamp");
        }
        // Source-shaped observation of the unchanged target normalization
        // boundary; this is not used to generate any force expectation.
        let normalized_goal = (target - START).normalize_or_zero();
        let requested = (-normalized_goal.z).atan2(normalized_goal.x);
        close(
            requested,
            scalar(row[20]),
            2.0e-6,
            "original requested-angle boundary",
        );
        let angle_coefficient =
            (requested - object.get_orientation()).abs() / std::f32::consts::FRAC_PI_4;
        println!(
            "REQUEST {name} normalized_angle={:08x} angle_coefficient={:08x}",
            requested.to_bits(),
            angle_coefficient.min(1.0).to_bits()
        );
        println!(
            "ENTRY {name} yaw={:08x} direction={:08x},{:08x} forward={:08x}",
            object.get_orientation().to_bits(),
            direction.x.to_bits(),
            direction.y.to_bits(),
            object.forward_speed_2d().to_bits()
        );
    }
    let tick = game.update_with_dt(DT);
    assert_eq!((tick.frame, tick.steps_run), (2, 1));
    assert!(!tick.budget_hit);
    assert_eq!(tick.accumulated_time_seconds, 0.0);
    assert_eq!(game.host_objects().registered_len(), 1);
    let object = game.host_object(id).unwrap();
    active_guards(object);
    assert_eq!(object.motion.locomotor.cur_locomotor_name.as_deref(), Some(loco.as_str()));
    assert_eq!(object.movement.max_speed, binding.movement.max_speed);
    assert_eq!(object.movement.acceleration, binding.movement.acceleration);
    assert_eq!(object.motion.locomotor.braking, binding.braking);
    assert_eq!(object.movement.target_position, Some(target));
    assert!(object.status.moving && object.is_motive(tick.frame));
    let yaw = object.get_orientation();
    let direction = object.unit_direction_vector_2d();
    let marched = physics_friction::marched_velocity(object, START);
    let friction = object.movement.velocity - marched;
    let impulse = marched - initial;
    let position = object.get_position();
    println!(
        "RESULT {name} yaw={:08x} direction={:08x},{:08x} marched={:08x},{:08x} final={:08x},{:08x} friction={:08x},{:08x} position={:08x},{:08x}",
        yaw.to_bits(),
        direction.x.to_bits(),
        direction.y.to_bits(),
        marched.x.to_bits(),
        marched.z.to_bits(),
        object.movement.velocity.x.to_bits(),
        object.movement.velocity.z.to_bits(),
        friction.x.to_bits(),
        friction.z.to_bits(),
        position.x.to_bits(),
        position.z.to_bits()
    );
    // These independent heading checks execute before the force comparison on
    // both baseline and candidate. Force never supplies an expected direction.
    close(yaw, scalar(row[7]), 2.0e-6, "frozen supplied post-turn yaw");
    close(
        direction.x,
        scalar(row[11]),
        2.0e-6,
        "frozen supplied post-turn direction X",
    );
    close(
        direction.y,
        -scalar(row[12]),
        2.0e-6,
        "frozen supplied post-turn direction Z",
    );
    if name.starts_with("turn_") {
        assert!(
            (yaw - scalar(row[5])).abs() > 0.25,
            "actual turn precedes force"
        );
    }
    assert!(
        impulse.x.hypot(impulse.z) > 0.0,
        "scheduled force was nonzero"
    );
    assert!(
        (position - START).length() > 0.1,
        "live scheduled position moved"
    );
    close(
        position.x - START.x,
        marched.x * DT,
        2.0e-5,
        "one X position integration",
    );
    close(
        position.z - START.z,
        marched.z * DT,
        2.0e-5,
        "one Z position integration",
    );
    // The original PhysicsUpdate lateral dot decomposition is intentionally
    // retained. Check it separately from the frozen force-stage expectation.
    let lateral = marched.x * -direction.y + marched.z * direction.x;
    let coefficient = object.get_lateral_friction();
    assert!(coefficient > 0.0);
    close(
        friction.x,
        -coefficient * lateral * -direction.y,
        4.0e-5,
        "later lateral friction X",
    );
    close(
        friction.z,
        -coefficient * lateral * direction.x,
        4.0e-5,
        "later lateral friction Z",
    );
    if name.starts_with("turn_") || name == "component_cancellation" {
        assert!(
            friction.x.hypot(friction.z) > 0.01,
            "later friction is independently observable"
        );
    }
    // A hard turn and a launch from reverse hit independent limits on
    // braking and starting speed. The first admitted walker has the same
    // deterministic stride in every isolated world.
    let change = match name {
        "axis_accel" => 3.,
        "diagonal_sign" | "diagonal_reflect" => -3.,
        "turn_snapshot" | "turn_limited" => -60. / 0.22 * DT,
        "component_cancellation" | "reverse_clamp" => {
            assert_eq!(id.0, 1);
            let start_time = 0.22 + 0.28 * (22_826. / 65_535.);
            scalar(row[14]) / start_time * DT
        }
        _ => panic!("unknown walking scenario {name}"),
    };
    let heading = host_vector(&row, 11);
    let expected = heading * change;
    assert!(impulse.abs_diff_eq(expected, 3.0e-5), "{name}: {impulse:?} vs {expected:?}");
    assert!(marched.abs_diff_eq(initial + expected, 3.0e-5));
    close(
        impulse.x * direction.y - impulse.z * direction.x,
        0.0,
        3.0e-5,
        "force follows the post-turn heading",
    );
    impulse
}

#[test]
fn axis_positive_force_control() {
    run_case("axis_accel");
}
#[test]
fn diagonal_overspeed_applies_the_brake() {
    run_case("diagonal_sign");
}
#[test]
fn reflected_diagonal_applies_the_same_brake() {
    run_case("diagonal_reflect");
}
#[test]
fn lateral_drift_allows_forward_acceleration() {
    run_case("component_cancellation");
}
#[test]
fn reverse_motion_obeys_the_walker_start_time() {
    run_case("reverse_clamp");
}
#[test]
fn turn_brakes_along_the_new_heading() {
    run_case("turn_snapshot");
}
#[test]
fn limited_turn_brakes_along_the_new_heading() {
    run_case("turn_limited");
}
#[test]
fn limiting_a_turn_changes_brake_direction_but_preserves_strength() {
    let full = run_case("turn_snapshot");
    let limited = run_case("turn_limited");
    close(full.length(), limited.length(), 3.0e-5, "same brake strength");
    assert!(limited.x < full.x && limited.z > full.z);
}
