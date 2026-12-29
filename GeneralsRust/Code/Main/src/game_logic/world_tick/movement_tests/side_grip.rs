//! Enhanced split grip: one side of the running gear in mud.
use super::*;
use crate::game_logic::ground_surface::{GroundSurface, SideGrip};
use generals_sim::{material::Material, world_rules::MotionRules};

const START: Vec3 = Vec3::new(40., 0., 82.);
const GOAL: Vec3 = Vec3::new(260., 0., 82.);

/// Concrete, with mud in every tile row south of z = 80: a hull driving
/// east along z = 82 has its left side (toward -z) in the mud.
fn half_mud() -> GroundSurface {
    let mut cells = vec![Material::Concrete as u8; 32 * 32];
    for row in 0..8 {
        for col in 0..32 {
            cells[row * 32 + col] = Material::Mud as u8;
        }
    }
    GroundSurface::new(32, 0, cells.into())
}

fn driver(appearance: LocomotorAppearance) -> Object {
    let mut template = ThingTemplate::new("SplitDriver");
    template.add_kind_of(KindOf::Vehicle);
    template.geometry.geometry_info.authored = true;
    template.geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Box;
    template.geometry.geometry_info.major_radius = 9.;
    template.geometry.geometry_info.minor_radius = 6.;
    let mut unit = Object::new(template, ObjectId(9601), Team::USA);
    hand_locomotor(&mut unit, appearance);
    unit.set_status_moving(true);
    unit.motion.surface.ground_height = 0.;
    unit.motion.locomotor.braking = 30.;
    unit.set_position(START);
    unit.set_orientation(0.);
    unit.movement.max_speed = 30.;
    unit.movement.acceleration = 30.;
    unit.movement.turn_rate = 2.;
    unit.movement.target_position = Some(GOAL);
    unit
}

/// Drive to the goal. Returns the track (positions per frame) and the
/// frame of arrival, if any.
fn drive(map: GroundSurface, rules: MotionRules, appearance: LocomotorAppearance) -> (Vec<Vec3>, Option<usize>) {
    let mut logic = GameLogic::new();
    logic.rules.motion_rules = rules;
    logic.battle.environment.ground_surface = Some(map);
    let id = ObjectId(9601);
    logic.objects.insert(id, driver(appearance));
    let mut track = Vec::new();
    for frame in 0..900 {
        logic.update_movement_for_test(&[id], 1. / 30.);
        logic.tick_physics_collisions_all();
        let unit = &logic.objects[&id];
        track.push(unit.get_position());
        if unit.movement.target_position.is_none() {
            return (track, Some(frame));
        }
    }
    (track, None)
}

fn even() -> GroundSurface {
    GroundSurface::new(32, 0, vec![Material::Concrete as u8; 32 * 32].into())
}

#[test]
fn split_grip_reads_each_side_from_the_saved_surface() {
    let map = half_mud();
    let unit = driver(LocomotorAppearance::Treads);
    let sides = unit.side_grip(MotionRules::Enhanced, Some(&map), 0.);
    assert!(sides.left < sides.right, "{sides:?}");
    assert!(sides.pull() > 0., "the hull yaws toward the mud: {sides:?}");
    assert!(sides.traction() < 1.);
    assert_eq!(unit.side_grip(MotionRules::Classic, Some(&map), 0.), SideGrip::EVEN);
    assert_eq!(unit.side_grip(MotionRules::Enhanced, Some(&even()), 0.), SideGrip::EVEN);
    assert_eq!(SideGrip::EVEN.pull(), 0.);
    assert_eq!(SideGrip::EVEN.traction(), 1.);
    // Turned around, the mud is on the right and the pull reverses.
    let mut back = driver(LocomotorAppearance::Treads);
    back.set_orientation(std::f32::consts::PI);
    assert!(back.side_grip(MotionRules::Enhanced, Some(&map), 0.).pull() < 0.);
    // Airborne hulls and motorcycles never split.
    let mut bike = driver(LocomotorAppearance::Motorcycle);
    assert_eq!(bike.side_grip(MotionRules::Enhanced, Some(&map), 0.), SideGrip::EVEN);
    bike.set_position(START + Vec3::Y * 5.);
    assert_eq!(unit.side_grip(MotionRules::Enhanced, Some(&map), 5.), SideGrip::EVEN);
}

#[test]
fn one_side_in_mud_drifts_toward_it_and_still_arrives() {
    for appearance in [LocomotorAppearance::Treads, LocomotorAppearance::WheelsFour] {
        let (straight, straight_at) = drive(even(), MotionRules::Enhanced, appearance);
        let (split, split_at) = drive(half_mud(), MotionRules::Enhanced, appearance);
        let straight_at = straight_at.expect("even ground arrives");
        let split_at = split_at.unwrap_or_else(|| panic!("{appearance:?} stuck at {:?}", split.last()));
        let drift = split.iter().map(|p| START.z - p.z).fold(0f32, f32::max);
        assert!(straight.iter().all(|p| (p.z - START.z).abs() < 1e-3), "{appearance:?}");
        assert!(drift > 1., "{appearance:?} visibly drifts into the mud: {drift}");
        assert!(drift < 20., "{appearance:?} stays on its route: {drift}");
        assert!(split_at >= straight_at, "{appearance:?} {split_at} {straight_at}");
        assert!(split.last().unwrap().distance(GOAL) < 15., "{:?}", split.last());
        // Deterministic replay.
        assert_eq!(drive(half_mud(), MotionRules::Enhanced, appearance), (split, Some(split_at)));
    }
}

#[test]
fn classic_ignores_split_ground() {
    for appearance in [LocomotorAppearance::Treads, LocomotorAppearance::WheelsFour] {
        assert_eq!(
            drive(half_mud(), MotionRules::Classic, appearance),
            drive(even(), MotionRules::Classic, appearance)
        );
    }
}

#[test]
fn rolling_turns_hold_the_lane_without_stopping_or_hunting() {
    for (speed, rate, acceleration, pivot, floor) in [
        (60., 180_f32, 1000., -0.33, 20.),
        (30., 90_f32, 30., -0.5, 7.5),
    ] {
        let mut logic = GameLogic::new();
        logic.rules.motion_rules = MotionRules::Enhanced;
        logic.battle.environment.ground_surface = Some(even());
        let id = ObjectId(9601);
        let mut unit = driver(LocomotorAppearance::WheelsFour);
        unit.movement.max_speed = speed;
        unit.movement.turn_rate = rate.to_radians();
        unit.movement.acceleration = acceleration;
        unit.motion.locomotor.braking = acceleration;
        unit.motion.locomotor.min_turn_speed = floor;
        unit.motion.locomotor.turn_pivot_offset = pivot;
        unit.movement.target_position = Some(START + Vec3::Z * 160.);
        logic.objects.insert(id, unit);
        let mut distance = 0.;
        let mut yaw = 0_f32;
        let mut last = START;
        let mut previous = 0.;
        for frame in 0..400 {
            logic.update_movement_for_test(&[id], 1. / 30.);
            logic.tick_physics_collisions_all();
            let unit = &logic.objects[&id];
            let position = unit.get_position();
            let angle = unit.get_orientation();
            yaw += (angle - previous).abs();
            previous = angle;
            distance += position.distance(last);
            if position.distance(START + Vec3::Z * 160.) < 5. { break; }
            if frame > 3 {
                assert!(position.distance(last) > 0.01, "stopped at {frame} {position}");
            }
            last = position;
        }
        assert!(distance < 180. && yaw < 2.2, "trip {distance}, total yaw {yaw}");
        assert!(last.z > START.z + 150., "failed to arrive at {last}");
    }
}
