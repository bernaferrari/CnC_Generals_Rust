use super::*;

#[test]
fn downhill_only_blocks_uphill() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Ski");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(1002), Team::USA);
    o.motion.locomotor.loco_appearance = crate::game_logic::LocomotorAppearance::LegsTwo;
    o.motion.locomotor.downhill_only = true;
    o.set_position(Vec3::new(0.0, 10.0, 0.0));
    o.movement.max_speed = 30.0;
    o.movement.acceleration = 100.0;
    o.movement.target_position = Some(Vec3::new(20.0, 20.0, 0.0)); // uphill
    let p0 = o.get_position();
    o.update_movement(
        1.0 / 30.0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        0,
    );
    // Should not advance toward uphill goal.
    assert!((o.get_position() - p0).length() < 1e-3);
}

#[test]
fn physics_keeps_upward_speed_when_downhill_only() {
    use crate::game_logic::{KindOf, LocomotorAppearance, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Truck");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(1003), Team::USA);
    o.motion.locomotor.loco_appearance = LocomotorAppearance::WheelsFour;
    o.motion.locomotor.downhill_only = true;
    o.motion.physics_motion.stick_to_ground = false;
    o.motion.physics_motion.allow_to_fall = true;
    o.set_position(Vec3::new(0.0, 5.0, 0.0));
    o.movement.velocity = Vec3::new(0.0, 10.0, 0.0);
    o.movement.target_position = None;
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let _ = o.tick_physics_motion_step(0, 0.0, &mut health_events);
    assert!(
        o.get_position().y > 5.0,
        "physics must not snap an uphill step, y={}",
        o.get_position().y
    );
    assert!(
        o.movement.velocity.y > 0.0,
        "physics must not clear upward speed, vy={}",
        o.movement.velocity.y
    );
}

#[test]
fn group_speed_factor_scales_desired() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Grp");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(1003), Team::USA);
    o.set_orientation(0.0);
    o.set_position(Vec3::ZERO);
    o.movement.max_speed = 40.0;
    o.movement.acceleration = 1000.0;
    o.motion.locomotor.group_speed_factor = 0.5;
    o.movement.target_position = Some(Vec3::new(100.0, 0.0, 0.0));
    o.update_movement(
        1.0 / 30.0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        0,
    );
    // With half group speed, shouldn't hit full 40 quickly.
    assert!(o.movement.velocity.length() < 35.0);
}

#[test]
fn calc_lift_positive_when_below_preferred() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut t = ThingTemplate::new("Lift");
    t.add_kind_of(KindOf::Aircraft);
    let mut o = Object::new(t, ObjectId(1004), Team::USA);
    let mut definition =
        game_engine::common::ini::ini_locomotor::LocomotorTemplate::new("TypedPositiveLift".into());
    definition
        .surfaces
        .add_surface(game_engine::common::ini::ini_locomotor::LocomotorSurfaceTypeMask::AIR);
    definition.lift = 5.;
    definition.lift_damaged = 5.;
    let binding =
        generals_sim::object::locomotor_definition::admit_locomotor_definition(&definition)
            .unwrap();
    crate::game_logic::locomotor_bootstrap::apply_host_locomotor_binding(&mut o, &binding);
    o.movement.velocity.y = 0.0;
    let lift = o.lift_per_tick_squared(10.0, 20.0);
    assert!(lift > 0.0, "lift={lift}");
}

#[test]
fn calc_slow_down_dist_fudge() {
    use crate::game_logic::calc_slow_down_dist;
    assert_eq!(calc_slow_down_dist(10.0, 20.0, 5.0), 0.0);
    let d = calc_slow_down_dist(20.0, 0.0, 10.0);
    assert!((d - 21.0).abs() < 1e-3, "d={d}");
}

#[test]
fn pivot_offset_moves_center() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Piv");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(991), Team::USA);
    o.set_position(Vec3::ZERO);
    o.set_orientation(0.0);
    o.display.selection_radius = 10.0;
    o.motion.locomotor.turn_pivot_offset = -1.0;
    let p0 = o.get_position();
    let _ = o.rotate_obj_around_loco_pivot(Vec3::new(0.0, 0.0, 100.0), 0.2);
    let p1 = o.get_position();
    assert!((p1 - p0).length() > 1e-4, "pivot turn should move center");
}

#[test]
fn move_towards_angle_with_min_speed() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Ang");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(992), Team::USA);
    // C++ movement and facing run only through the AI's current Locomotor.
    crate::fixture_content::locomote(&mut o, &["Surfaces = GROUND", "Speed = 30", "Acceleration = 100", "TurnRate = 180"]);
    o.set_position(Vec3::ZERO);
    o.motion.locomotor.min_speed = 10.0;
    o.movement.max_speed = 30.0;
    o.movement.acceleration = 100.0;
    o.set_locomotor_goal_orientation(0.0);
    let mut world = crate::game_logic::GameLogic::new();
    world.objects.insert(ObjectId(992), o);
    world.update_movement_for_test(&[ObjectId(992)], 1.0 / 30.0);
    let object = world.objects.get(&ObjectId(992)).unwrap();
    assert!(object.get_position().x > 0.0 || object.movement.velocity.x > 0.0);
    assert_eq!(
        object.motion.locomotor.locomotor_goal_type,
        crate::game_logic::LocoGoalType::Angle
    );
    assert!(object.movement.target_position.is_none());
}

#[test]
fn wander_offset_oscillates() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut t = ThingTemplate::new("Wan");
    t.add_kind_of(KindOf::Infantry);
    let mut o = Object::new(t, ObjectId(993), Team::USA);
    o.motion.locomotor.wander_width_factor = 1.0;
    o.motion.locomotor.wander_offset_increment = 0.1;
    let mut saw_pos = false;
    let mut saw_neg = false;
    for _ in 0..200 {
        let w = o.tick_wander_angle_offset(1.0);
        if w > 0.05 {
            saw_pos = true;
        }
        if w < -0.05 {
            saw_neg = true;
        }
    }
    assert!(saw_pos && saw_neg, "wander should oscillate both ways");
}

#[test]
fn wings_maintain_circles() {
    use crate::game_logic::{KindOf, LocomotorAppearance, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Wing");
    t.add_kind_of(KindOf::Aircraft);
    let mut o = Object::new(t, ObjectId(981), Team::USA);
    o.motion.locomotor.loco_appearance = LocomotorAppearance::Wings;
    o.set_position(Vec3::new(100.0, 50.0, 0.0));
    o.movement.velocity = Vec3::new(10.0, 0.0, 0.0);
    o.motion.physics.motive_force_expires = 5;
    o.status.airborne_target = true;
    o.motion.locomotor.min_speed = 20.0;
    o.motion.locomotor.circling_radius = 40.0;
    o.motion.locomotor.maintain_pos = Some(Vec3::new(0.0, 50.0, 0.0));
    o.motion.locomotor.maintain_pos_valid = true;
    let p0 = o.get_position();
    o.maintain_position_wings(1.0 / 30.0, 0);
    let p1 = o.get_position();
    // Should have moved (circling), not stayed put.
    assert!(
        (p1 - p0).length() > 1e-3,
        "wings maintain should move along circle"
    );
}

#[test]
fn fix_invalid_position_pushes_off_cliff() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Fix");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(982), Team::USA);
    o.motion.surface.cell_is_cliff = true;
    o.movement.velocity = Vec3::new(5.0, 0.0, 0.0);
    o.set_orientation(0.0);
    assert!(o.fix_invalid_position(0));
    // Should have applied force (velocity changed or accel path ran).
    assert!(o.is_motive(0) || o.movement.velocity.x < 5.0);
}

/// C++ Locomotor::fixInvalidPosition is reached only from
/// locoUpdate_moveTowardsPosition (Locomotor.cpp:968-977); an idle object on
/// invalid terrain takes maintainCurrentPosition and is not nudged.
#[test]
fn idle_object_on_invalid_terrain_is_not_nudged_by_fix_invalid_position() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("IdleInvalid");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(984), Team::USA);
    o.motion.surface.on_invalid_movement_terrain = true;
    o.set_position(Vec3::new(10.0, 0.0, 10.0));
    o.set_orientation(0.0);
    assert!(o.movement.target_position.is_none());
    o.update_movement(
        1.0 / 30.0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        0,
    );
    assert!(!o.is_motive(0));
    assert!(o.movement.velocity.length() < 1e-6);
    assert_eq!(o.get_position(), Vec3::new(10.0, 0.0, 10.0));
}

#[test]
fn thrust_moves_toward_goal() {
    use crate::game_logic::{KindOf, LocomotorAppearance, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Thr");
    t.add_kind_of(KindOf::Aircraft);
    let mut o = Object::new(t, ObjectId(983), Team::USA);
    // C++ movement and facing run only through the AI's current Locomotor.
    crate::fixture_content::locomote(&mut o, &["Surfaces = AIR", "Speed = 50", "Acceleration = 100", "TurnRate = 180", "Appearance = THRUST"]);
    o.motion.locomotor.loco_appearance = LocomotorAppearance::Thrust;
    o.set_position(Vec3::ZERO);
    o.movement.max_speed = 50.0;
    o.movement.acceleration = 100.0;
    o.motion.locomotor.min_speed = 5.0;
    o.move_towards_thrust(Vec3::new(100.0, 20.0, 0.0), 100.0, 40.0, 1.0 / 30.0, 0);
    // C++ Locomotor::moveTowardsPosition (Thrust) only applyForce()s; the
    // PhysicsUpdate of the next frame integrates it into velocity/position.
    assert!(
        o.motion.physics.pending_velocity_change.length() > 1e-3,
        "thrust must apply a motive force toward the goal, accel={:?}",
        o.motion.physics.pending_velocity_change
    );
}

#[test]
fn wheels_cap_speed_while_turning() {
    use crate::game_logic::{KindOf, LocomotorAppearance, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Wheel");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(971), Team::USA);
    o.motion.locomotor.loco_appearance = LocomotorAppearance::WheelsFour;
    o.set_orientation(0.0);
    o.movement.max_speed = 60.0;
    o.movement.acceleration = 1000.0;
    o.movement.turn_rate = 0.5;
    o.motion.locomotor.min_turn_speed = 15.0;
    o.movement.target_position = Some(Vec3::new(0.0, 0.0, 100.0));
    o.update_movement(
        1.0 / 30.0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        0,
    );
    // Hard turn: wheels should not instantly reach 60.
    assert!(o.movement.velocity.length() < 40.0);
}

#[test]
fn calc_min_turn_radius_finite() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut t = ThingTemplate::new("R");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(972), Team::USA);
    o.motion.locomotor.min_speed = 30.0;
    o.movement.turn_rate = std::f32::consts::PI; // rad/sec
    let r = o.calc_min_turn_radius();
    assert!(r.is_finite() && r > 0.0 && r < 1000.0, "r={r}");
}

#[test]
fn ultra_accurate_adds_extra_friction() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut t = ThingTemplate::new("UA");
    t.add_kind_of(KindOf::Infantry);
    let mut o = Object::new(t, ObjectId(973), Team::USA);
    crate::fixture_content::locomote(&mut o, &["Surfaces = GROUND", "Extra2DFriction = 0.1"]);
    o.motion.locomotor.ultra_accurate = true;
    o.set_locomotor_physics_options();
    assert!((o.motion.physics_motion.extra_friction - 0.6).abs() < 1e-5);
}

#[test]
fn rotate_towards_position_sets_turning() {
    use crate::game_logic::{KindOf, Object, ObjectId, PhysicsTurningType, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Rot");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(961), Team::USA);
    o.set_orientation(0.0);
    o.movement.turn_rate = std::f32::consts::FRAC_PI_2; // 90 deg/sec
    let (turning, rel) = o.rotate_towards_position(Vec3::new(0.0, 0.0, 10.0), 1.0 / 30.0);
    assert!(rel.abs() > 0.1);
    assert_ne!(turning, PhysicsTurningType::TurnNone);
    assert_eq!(o.motion.physics.physics_turning, turning);
}

#[test]
fn maintain_position_scrubs_ground_velocity() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Maint");
    t.add_kind_of(KindOf::Infantry);
    let mut o = Object::new(t, ObjectId(962), Team::USA);
    o.movement.velocity = Vec3::new(5.0, 0.0, 3.0);
    o.movement.target_position = None;
    o.update_movement(
        1.0 / 30.0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        0,
    );
    assert!(o.motion.locomotor.maintain_pos_valid);
    assert!(
        o.movement.velocity.x.abs() < 1e-3 && o.movement.velocity.z.abs() < 1e-3,
        "ground maintain should scrub 2D vel"
    );
}

#[test]
fn handle_behavior_z_sea_level_snaps() {
    use crate::game_logic::{KindOf, LocomotorBehaviorZ, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Sea");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(963), Team::USA);
    o.motion.locomotor.loco_behavior_z = LocomotorBehaviorZ::SeaLevel;
    o.set_position(Vec3::new(0.0, 12.0, 0.0));
    assert!(o.handle_behavior_z(3.0, None, 0));
    assert!((o.get_position().y - 3.0).abs() < 1e-4);
}
