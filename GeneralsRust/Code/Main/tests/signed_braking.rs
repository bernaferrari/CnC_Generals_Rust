//! One scheduled step starting above the speed limit. Admission preserves
//! the authored sign, while a brake always reduces speed toward the goal.

use game_engine::common::ini::ini_locomotor::LocomotorStore;
use generals_main::game_logic::locomotor_bootstrap::resolve_host_locomotor_binding_from_store;
use generals_main::game_logic::{
    GameLogic, KindOf, LocoGoalType, LocomotorAppearance, Object, Team, ThingTemplate,
};
use glam::Vec3;

const ORIGINAL: &str = include_str!("fixtures/signed_braking_original.txt");
const DT: f32 = 1.0 / 30.0;
const TARGET: Vec3 = Vec3::new(1000.0, 0.0, 0.0);

fn bits(value: &str) -> u32 {
    u32::from_str_radix(value, 16).unwrap()
}
fn scalar(value: &str) -> f32 {
    f32::from_bits(bits(value))
}
fn rows(family: &str) -> Vec<Vec<&str>> {
    ORIGINAL
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>())
        .filter(|row| row.first() == Some(&family))
        .collect()
}
fn eq_bits(actual: f32, expected: &str, context: &str) {
    assert_eq!(
        actual.to_bits(),
        bits(expected),
        "{context}: {actual} vs {}",
        scalar(expected)
    );
}
fn assert_isolated(object: &Object) {
    assert_eq!(object.motion.locomotor.loco_appearance, LocomotorAppearance::Other);
    assert_eq!(object.get_orientation(), 0.0);
    assert!(!object.motion.locomotor.is_braking);
    assert_eq!(object.motion.locomotor.braking_factor, 1.0);
    assert!(!object.motion.locomotor.ultra_accurate);
    assert!(!object.motion.locomotor.moving_backwards);
    assert!(!object.motion.locomotor.doing_three_point_turn);
    assert!(!object.motion.navigation.waiting_for_path);
    assert!(!object.motion.blocking.is_blocked);
    assert!(!object.motion.blocking.is_blocked_and_stuck);
    assert_eq!(object.motion.blocking.num_frames_blocked, 0);
    assert!(object.movement.path.is_empty());
    assert_eq!(object.motion.navigation.path_extra_distance, 0.0);
    assert_eq!(object.motion.locomotor.group_speed_factor, 1.0);
    assert!(object.motion.blocking.bump_speed_limit >= object.movement.max_speed);
    assert_eq!(object.effective_max_speed(), object.movement.max_speed);
    assert_ne!(object.motion.locomotor.locomotor_goal_type, LocoGoalType::PositionExplicit);
    assert!(object.motion.locomotor.desired_speed >= object.movement.max_speed);
    assert_eq!(object.motion.locomotor.wander_width_factor, 0.0);
    assert_eq!(object.motion.physics.contained_items_mass, 0.0);
    assert!(!object.orders.worker_ai_update);
    assert!(object.work.dozer_tasks.requests[0].target.is_none());
    assert!(object.work.dozer_tasks.requests[1].target.is_none());
    assert!(object.work.supply.preferred_dock_id.is_none());
    assert_eq!(object.physics_get_mass(), 1.0);
    assert_eq!(object.motion.physics.pending_velocity_change.x, 0.0);
    assert_eq!(object.motion.physics.pending_velocity_change.z, 0.0);
    assert_eq!(object.movement.velocity.z, 0.0);
    assert_eq!(object.motion.surface.ground_height, 0.0);
    assert!(!object.height_treats_as_airborne(object.get_position().y));
    assert!(object.motion.collision.collision_interaction.current_overlap.is_none());
    assert!(object.motion.collision.collision_interaction.previous_overlap.is_none());
    assert!(object.motion.collision.collision_interaction.last_collidee.is_none());
}

fn run_case(name: &str) {
    let cases = rows("live");
    assert_eq!(cases.len(), 9);
    let row = cases.iter().find(|r| r[1] == name).unwrap();
    assert_eq!(row.len(), 20);
    let mut game = GameLogic::new();
    assert_eq!(game.get_frame(), 0);
    assert_eq!(game.host_objects().registered_len(), 0);
    // Movement first wakes at frame 1. A frame-0-only tick is not evidence.
    let warm = game.update_with_dt(DT);
    assert_eq!((warm.frame, warm.steps_run), (1, 1));
    assert!(!warm.budget_hit);
    assert_eq!(warm.accumulated_time_seconds, 0.0);
    let loco_name = format!("SignedForceLocomotor_{name}");
    let unit_name = format!("SignedForceUnit_{name}");
    // Zero braking gives infinite approach distance. Keep its minimum equal to
    // the goal so approach cannot replace the tested speed gap.
    let minimum = if name.ends_with("zero") { 60.0 } else { 0.0 };
    let ini = format!(
        "Locomotor {loco_name}\nSurfaces = GROUND\nSpeed = 60\nAcceleration = 30\nBraking = {}\nAppearance = OTHER\nMinSpeed = {minimum}\nWanderWidthFactor = 0\nZAxisBehavior = NO_Z_MOTIVE_FORCE\nEnd\n",
        row[2]
    );
    let mut store = LocomotorStore::new_owned();
    assert_eq!(store.apply_source(&ini).unwrap(), 1);
    {
        let parsed = store.find_template(&loco_name).unwrap();
        eq_bits(parsed.braking, row[8], "parsed original frame braking");
        eq_bits(parsed.max_speed, row[7], "parsed original frame goal");
    }
    let binding = resolve_host_locomotor_binding_from_store(&store, &loco_name).unwrap();
    eq_bits(binding.braking, row[5], "bound host braking");
    eq_bits(binding.movement.max_speed, row[4], "bound host goal");
    game.admit_locomotor_definitions(store).unwrap();
    let mut template = ThingTemplate::new(&unit_name);
    template
        .set_health(100.0)
        .add_kind_of(KindOf::Worker)
        .set_locomotor_name(&loco_name);
    game.definitions.templates.insert(unit_name.clone(), template);
    let id = game
        .create_object(&unit_name, Team::USA, Vec3::ZERO)
        .unwrap();
    assert_eq!(game.host_objects().registered_len(), 1);
    assert!(game.unit_command_set_orientation(id, 0.0));
    {
        let object = game.host_object_mut(id).unwrap();
        eq_bits(
            object.motion.locomotor.braking,
            row[5],
            "admitted braking without field repair",
        );
        eq_bits(
            object.movement.max_speed,
            row[4],
            "admitted goal without field repair",
        );
        assert_eq!(object.motion.locomotor.min_speed, minimum);
        assert_eq!(object.motion.locomotor.loco_appearance, binding.appearance);
        assert!(object.is_mobile());
        assert!(object.can_move());
        assert_eq!(object.movement.velocity, Vec3::ZERO);
        assert_eq!(object.motion.physics.pending_velocity_change, Vec3::ZERO);
        object.add_velocity(Vec3::new(scalar(row[3]), 0.0, 0.0));
    }
    assert!(game.move_object_to(id, TARGET));
    {
        let object = game.host_object(id).unwrap();
        assert_eq!(object.movement.target_position, Some(TARGET));
        assert!(object.status.moving);
        assert!(object.is_alive());
        assert_isolated(object);
        eq_bits(object.motion.locomotor.braking * DT, row[17], "signed host step");
        eq_bits(
            object.movement.max_speed - object.movement.velocity.x,
            row[18],
            "host gap",
        );
        if name.ends_with("equal") {
            assert_eq!(
                (object.motion.locomotor.braking * DT).abs().to_bits(),
                (object.movement.max_speed - object.movement.velocity.x)
                    .abs()
                    .to_bits(),
                "strict equality must be real after parsing/binding"
            );
        }
        if name == "zero_gap" {
            assert_eq!(object.movement.velocity.x, object.movement.max_speed);
        }
    }
    let tick = game.update_with_dt(DT);
    assert_eq!((tick.frame, tick.steps_run), (2, 1));
    assert!(!tick.budget_hit);
    assert_eq!(tick.accumulated_time_seconds, 0.0);
    assert_eq!(game.host_objects().registered_len(), 1);
    let object = game.host_object(id).unwrap();
    assert_isolated(object);
    assert!(object.is_alive());
    assert!(object.is_motive(tick.frame));
    assert!(object.status.moving);
    assert_eq!(object.movement.target_position, Some(TARGET));
    assert!(object.get_position().x < TARGET.x - 100.0);
    println!(
        "{name}: frame={} speed={:08x} x={:08x} brake={:08x} goal={:08x}",
        tick.frame,
        object.movement.velocity.x.to_bits(),
        object.get_position().x.to_bits(),
        object.motion.locomotor.braking.to_bits(),
        object.movement.max_speed.to_bits()
    );
    let initial = scalar(row[3]);
    let goal = scalar(row[4]);
    let speed = (initial - scalar(row[17]).abs()).max(goal);
    assert_eq!(object.movement.velocity.x.to_bits(), speed.to_bits(), "{name}");
    assert_eq!(object.get_position().x.to_bits(), (speed * DT).to_bits(), "{name}");
    assert!((goal..=initial).contains(&object.movement.velocity.x));
    if name.starts_with("negative_") {
        let positive = name.replacen("negative_", "positive_", 1);
        let control = cases.iter().find(|r| r[1] == positive).unwrap();
        eq_bits(object.movement.velocity.x, control[15], "same speed for either sign");
        eq_bits(object.get_position().x, control[16], "same displacement for either sign");
    }
}

#[test]
fn negative_large_clamps_to_signed_gap() {
    run_case("negative_large");
}
#[test]
fn negative_below_brakes_without_reversing_the_impulse() {
    run_case("negative_below");
}
#[test]
fn negative_equal_reaches_the_target_without_overshooting() {
    run_case("negative_equal");
}
#[test]
fn positive_large_clamps() {
    run_case("positive_large");
}
#[test]
fn positive_below_brakes() {
    run_case("positive_below");
}
#[test]
fn positive_equal_brakes() {
    run_case("positive_equal");
}
#[test]
fn positive_zero_rate_keeps_velocity() {
    run_case("positive_zero");
}
#[test]
fn negative_zero_rate_keeps_velocity() {
    run_case("negative_zero");
}
#[test]
fn zero_gap_skips_force() {
    run_case("zero_gap");
}

#[test]
fn original_scalar_controls_and_adapter_distinction_are_retained() {
    let controls = rows("scalar");
    assert_eq!(controls.len(), 9);
    assert_eq!(controls[0][3], "bf800000"); // -2 braking clamps to negative gap.
    assert_eq!(controls[1][3], "3f000000"); // Smaller negative braking pushes away.
    assert_eq!(controls[2][3], "3f800000"); // Equality deliberately does not clamp.
    assert_eq!(controls[6][3], "80000000"); // Original force retains negative zero.
    assert_eq!(controls[7][3], "00000000");
    assert_eq!(controls[8][5], "0"); // Zero gap never applies force.
    assert!(rows("live").iter().any(|r| r[9] != r[12]));
    assert!(rows("live").iter().any(|r| r[10] != r[13]));
}
