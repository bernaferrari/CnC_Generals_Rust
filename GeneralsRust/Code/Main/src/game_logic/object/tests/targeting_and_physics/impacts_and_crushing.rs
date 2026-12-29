use super::*;

#[test]
fn shock_wave_impulse_knocks_ground_units() {
    use crate::game_logic::host_enum_table_residual::{
        host_model_condition_has, MC_BIT_STUNNED, MC_BIT_STUNNED_FLAILING,
    };
    let mut tmpl = ThingTemplate::new("ShockVic");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(tmpl, ObjectId(1), Team::USA);
    o.movement.velocity = glam::Vec3::ZERO;
    assert!(o.apply_shock_wave_impulse(glam::Vec3::new(20.0, 10.0, 0.0)));
    assert!(o.motion.physics.pending_velocity_change.length() > 0.0);
    assert_eq!(o.movement.velocity, glam::Vec3::ZERO);
    assert!(o.is_shock_stunned());
    assert!(host_model_condition_has(
        o.model_condition_bits,
        MC_BIT_STUNNED_FLAILING
    ));
    // After flail window: STUNNED bit.
    o.motion.shock.stun_frames = 10;
    o.refresh_model_condition_bits();
    assert!(host_model_condition_has(
        o.model_condition_bits,
        MC_BIT_STUNNED
    ));
    assert!(!host_model_condition_has(
        o.model_condition_bits,
        MC_BIT_STUNNED_FLAILING
    ));
    // Aircraft immune.
    let mut at = ThingTemplate::new("ShockAir");
    at.add_kind_of(KindOf::Aircraft);
    let mut a = Object::new(at, ObjectId(2), Team::USA);
    a.status.airborne_target = true;
    assert!(!a.apply_shock_wave_impulse(glam::Vec3::new(20.0, 10.0, 0.0)));
}

#[test]
fn shock_force_mass_resistance_and_euler_witness() {
    let mut tmpl = ThingTemplate::new("ShockMassWitness");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(tmpl, ObjectId(934110), Team::USA);
    o.motion.physics.physics_mass = 4.0;
    o.motion.physics.contained_items_mass = 1.0;
    o.motion.shock.resistance = 0.25;
    o.status.airborne_target = false;
    o.set_position(Vec3::new(0.0, 10.0, 0.0));
    o.motion.surface.ground_height = 0.0;
    o.movement.velocity = Vec3::new(30.0, 0.0, 0.0);

    assert!(o.apply_shock_wave_impulse(Vec3::new(100.0, 50.0, 0.0)));
    // PhysicsUpdate.cpp:344-348 resistance first, then 304-319 F/m into
    // pending acceleration. Velocity is not replaced or mutated at admission.
    let expected_accel = Vec3::new(75.0, 37.5, 0.0) * (30.0 / 5.0);
    assert!(o.motion.physics.pending_velocity_change.abs_diff_eq(expected_accel, 1.0e-5));
    assert_eq!(o.movement.velocity, Vec3::new(30.0, 0.0, 0.0));

    o.integrate_physics_force_phase(0);
    // Gravity acts on the same tick as the resisted impulse.
    assert!(o
        .velocity_per_tick()
        .abs_diff_eq(Vec3::new(16.0, 7.5 + o.gravity_per_tick_squared(), 0.0), 1.0e-5));
}

#[test]
fn shock_force_motive_lateral_filter_witness() {
    let mut tmpl = ThingTemplate::new("ShockMotiveWitness");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(tmpl, ObjectId(934111), Team::USA);
    o.motion.physics.physics_mass = 2.0;
    o.motion.shock.resistance = 0.0;
    o.status.airborne_target = false;
    o.motion.physics.motive_force_expires = 10;

    assert!(o.apply_shock_wave_impulse(Vec3::new(40.0, 20.0, 30.0)));
    // At orientation zero the host facing is +X. PhysicsUpdate.cpp:307-314
    // keeps only the lateral XZ component while motive; vertical force is unchanged.
    assert!(o
        .motion.physics.pending_velocity_change
        .abs_diff_eq(Vec3::new(0.0, 300.0, 450.0), 1.0e-5));
}

#[test]
fn physics_force_euler_trajectory_matches_retail_witness() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let mut tmpl = ThingTemplate::new("PhysicsTrajectoryWitness");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(tmpl, ObjectId(934112), Team::USA);
    o.motion.physics.physics_mass = 2.0;
    o.set_position(Vec3::new(0.0, 1.0, 0.0));
    o.motion.surface.ground_height = 0.0;
    o.movement.velocity = Vec3::ZERO;
    o.motion.physics_motion.allow_to_fall = true;
    o.motion.collision.immune_to_falling_damage = true;

    // Pending slow-death-style force: F/m = (2, 4, 0). Retail gravity is
    // GameData -64 dist/sec^2 converted to -64/900 per logic frame^2.
    o.apply_tick_force(Vec3::new(4.0, 8.0, 0.0), 0);
    let g = -64.0_f32 / 900.0;
    let expected = [
        (Vec3::new(2.0, 4.0 + g, 0.0), Vec3::new(2.0, 5.0 + g, 0.0)),
        (Vec3::new(2.0, 4.0 + 2.0 * g, 0.0), Vec3::new(4.0, 9.0 + 3.0 * g, 0.0)),
        (Vec3::new(2.0, 4.0 + 3.0 * g, 0.0), Vec3::new(6.0, 13.0 + 6.0 * g, 0.0)),
    ];
    for (frame, (velocity, position)) in expected.into_iter().enumerate() {
        let _ = o.tick_physics_motion_step(frame as u32, 0.0, &mut health_events);
        assert!(
            o.velocity_per_tick().abs_diff_eq(velocity, 1.0e-5),
            "frame {frame}: velocity {} != {velocity}",
            o.velocity_per_tick()
        );
        assert!(
            o.get_position().abs_diff_eq(position, 1.0e-5),
            "frame {frame}: position {} != {position}",
            o.get_position()
        );
        assert_eq!(o.motion.physics.pending_velocity_change, Vec3::ZERO);
    }
}

#[test]
fn shock_stun_ticks_clear_model_bits() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    use crate::game_logic::host_enum_table_residual::{
        host_model_condition_has, MC_BIT_STUNNED, MC_BIT_STUNNED_FLAILING,
    };
    let mut tmpl = ThingTemplate::new("StunTick");
    tmpl.add_kind_of(KindOf::Infantry);
    let mut o = Object::new(tmpl, ObjectId(3), Team::USA);
    assert!(o.apply_shock_wave_impulse(glam::Vec3::new(1.5, 3.0, 0.0)));
    // C++ setStunned(true) arms no duration (Object.cpp:1832); IS_STUNNED
    // clears via relief only — |vel| < STUN_RELIEF_EPSILON or
    // !isSignificantlyAboveTerrain (PhysicsUpdate.cpp:671-683). The host
    // carries that as the u32::MAX no-duration sentinel in
    // shock_stun_frames, so tick until relief lands (bounce arcs decay
    // geometrically) instead of counting down a bounded timer.
    assert!(o.motion.shock.stun_frames > 0);
    for _ in 0..1200 {
        if o.motion.shock.stun_frames == 0 {
            break;
        }
        o.tick_shock_stun(0, &mut health_events);
    }
    assert_eq!(o.motion.shock.stun_frames, 0);
    assert!(!host_model_condition_has(
        o.model_condition_bits,
        MC_BIT_STUNNED_FLAILING
    ));
    assert!(!host_model_condition_has(
        o.model_condition_bits,
        MC_BIT_STUNNED
    ));
}

#[test]
fn ignore_collisions_and_overlap_helpers() {
    let mut a = Object::new(
        {
            let mut t = ThingTemplate::new("IgnA");
            t.add_kind_of(KindOf::Vehicle);
            t
        },
        ObjectId(301),
        Team::USA,
    );
    let b_id = ObjectId(302);
    assert!(!a.is_ignoring_collisions_with(b_id));
    a.set_ignore_collisions_with(Some(b_id));
    assert!(a.is_ignoring_collisions_with(b_id));
    a.set_ignore_collisions_with(None);
    assert!(!a.is_ignoring_collisions_with(b_id));

    a.add_physics_overlap(b_id);
    assert!(a.is_currently_overlapped(b_id));
    assert!(!a.was_previously_overlapped(b_id));
    a.advance_physics_overlap_frame();
    assert!(!a.is_currently_overlapped(b_id));
    assert!(a.was_previously_overlapped(b_id));
    a.motion.collision.collision_interaction.last_collidee = Some(b_id);
    assert_eq!(a.motion.collision.collision_interaction.last_collidee, Some(b_id));
}

#[test]
fn crush_selects_front_or_back_by_approach() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    use crate::game_logic::host_partition_collision_physics_residual::{
        select_crush_target_by_perp, CrushTarget,
    };
    assert_eq!(
        select_crush_target_by_perp(
            false,
            false,
            (4.0, 0.5),
            (0.0, 0.0),
            (1.0, 0.0),
            (1.0, 0.0),
            5.0,
        ),
        CrushTarget::FrontEndCrush
    );
    // Approach front of infantry: tank past front point only → front_crushed first.
    let mut vt = ThingTemplate::new("FrontCrushTank");
    vt.add_kind_of(KindOf::Vehicle);
    let mut tank = Object::new(vt, ObjectId(201), Team::USA);
    tank.motion.collision.crusher_level = 1;
    tank.set_orientation(0.0);
    tank.movement.velocity = glam::Vec3::new(5.0, 0.0, 0.0);
    // Front of inf at x≈5 (offset 5, facing +X): tank just past front.
    tank.set_position(glam::Vec3::new(5.5, 0.0, 0.2));

    let mut it = ThingTemplate::new("FrontCrushInf");
    it.add_kind_of(KindOf::Infantry);
    let mut inf = Object::new(it, ObjectId(202), Team::GLA);
    inf.motion.collision.crushable_level = 0;
    inf.display.selection_radius = 10.0;
    inf.set_orientation(0.0);
    inf.set_position(glam::Vec3::new(0.0, 0.0, 0.0));
    inf.active_body_ledger.health.current = 999999.0; // survive first non-total if needed
    inf.active_body_ledger.health.maximum = 999999.0;

    // With front selection + past front point, front_crushed set.
    // Use huge HP so we can observe flags before death if total.
    assert!(tank.check_for_overlap_collision(0, &mut inf, false, &mut health_events));
    // Either front crushed or total (if selector picked total and killed).
    assert!(
        inf.active_body_ledger.front_crushed || inf.active_body_ledger.back_crushed || inf.status.destroyed,
        "front={} back={} dead={}",
        inf.active_body_ledger.front_crushed,
        inf.active_body_ledger.back_crushed,
        inf.status.destroyed
    );
}

#[test]
fn crush_overlap_collision_kills_infantry() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    use crate::game_logic::host_usa_pilot::HostDeathType;
    let mut vt = ThingTemplate::new("CrusherTank");
    vt.add_kind_of(KindOf::Vehicle);
    let mut tank = Object::new(vt, ObjectId(91), Team::USA);
    tank.motion.collision.crusher_level = 1;
    tank.set_orientation(0.0); // faces +X
    tank.movement.velocity = glam::Vec3::new(5.0, 0.0, 0.0); // moving +X

    let mut it = ThingTemplate::new("CrushableInf");
    it.add_kind_of(KindOf::Infantry);
    let mut inf = Object::new(it, ObjectId(92), Team::GLA);
    inf.motion.collision.crushable_level = 0;
    inf.motion.collision.has_squish_collide = true;
    inf.display.selection_radius = 10.0;
    // Tank past infantry center along +X.
    inf.set_position(glam::Vec3::new(5.0, 0.0, 0.0));
    tank.set_position(glam::Vec3::new(6.0, 0.0, 0.0));

    assert!(tank.can_crush_only(&inf, false));
    assert!(tank.check_for_overlap_collision(0, &mut inf, false, &mut health_events));
    assert!(inf.status.destroyed || inf.active_body_ledger.health.current <= 0.0);
    if inf.status.destroyed {
        assert_eq!(inf.status.death_type, HostDeathType::Crushed);
    }
    // Allies do not crush.
    let mut a = Object::new(
        {
            let mut t = ThingTemplate::new("AllyInf");
            t.add_kind_of(KindOf::Infantry);
            t
        },
        ObjectId(93),
        Team::USA,
    );
    a.motion.collision.crushable_level = 0;
    a.set_position(glam::Vec3::new(5.0, 0.0, 0.0));
    tank.motion.collision.collision_interaction.current_overlap = None;
    tank.motion.collision.collision_interaction.previous_overlap = None;
    assert!(!tank.can_crush_only(&a, true));
    assert!(!tank.check_for_overlap_collision(0, &mut a, true, &mut health_events));
}

#[test]
fn own_tank_is_blocked_by_own_infantry() {
    // C++ AIUpdate.cpp:1289-1290: canCrushOrSquish is false for ALLIES,
    // so blockedBy stays true.
    let mut vt = ThingTemplate::new("OwnCrushTank");
    vt.add_kind_of(KindOf::Vehicle);
    let mut tank = Object::new(vt, ObjectId(501), Team::USA);
    bind_blocking_fixture_locomotor(&mut tank, "CrusaderLocomotor");
    tank.motion.collision.crusher_level = 1;
    tank.owner_player_id = Some(0);
    tank.set_orientation(0.0);
    tank.movement.velocity = glam::Vec3::new(5.0, 0.0, 0.0);
    tank.set_position(glam::Vec3::new(0.0, 0.0, 0.0));
    tank.display.selection_radius = 8.0;

    let mut it = ThingTemplate::new("OwnCrushInf");
    it.add_kind_of(KindOf::Infantry);
    let mut inf = Object::new(it, ObjectId(502), Team::USA);
    bind_blocking_fixture_locomotor(&mut inf, "BasicHumanLocomotor");
    inf.motion.collision.crushable_level = 0;
    inf.owner_player_id = Some(0);
    inf.set_position(glam::Vec3::new(4.0, 0.0, 0.0));
    inf.set_orientation(0.0);
    inf.display.selection_radius = 5.0;

    assert!(
        !tank.can_crush_only(&inf, true),
        "ALLIES must not crush (Object.cpp:1096)"
    );
    assert!(
        tank.ai_blocked_by(&inf, true),
        "own infantry still blocks the tank"
    );
    assert!(
        tank.ai_blocked_by(&inf, false),
        "a stale relationship flag cannot authorize crushing one's own unit"
    );
    inf.owner_player_id = Some(1);
    assert!(tank.ai_blocked_by(&inf, true), "an allied owner is protected");
    assert!(
        !tank.ai_blocked_by(&inf, false),
        "enemy infantry with lower crushable is crush-through"
    );
}

#[test]
fn crushable_car_uses_front_back_not_instant_squish() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // C++ PhysicsUpdate.cpp:1466-1743 TEST_CRUSH_ONLY: cars use crush points,
    // not SquishCollide HUGE.
    let mut vt = ThingTemplate::new("CarCrushTank");
    vt.add_kind_of(KindOf::Vehicle);
    let mut tank = Object::new(vt, ObjectId(511), Team::USA);
    tank.motion.collision.crusher_level = 2;
    tank.set_orientation(0.0);
    tank.movement.velocity = glam::Vec3::new(5.0, 0.0, 0.0);
    tank.set_position(glam::Vec3::new(0.0, 0.0, 0.0));
    tank.display.selection_radius = 8.0;

    let mut ct = ThingTemplate::new("CivilianCar");
    ct.add_kind_of(KindOf::Vehicle);
    let mut car = Object::new(ct, ObjectId(512), Team::Neutral);
    car.motion.collision.crushable_level = 1;
    car.motion.collision.crusher_level = 0;
    car.display.selection_radius = 10.0;
    car.set_orientation(0.0);
    car.set_position(glam::Vec3::new(10.0, 0.0, 0.0));
    car.active_body_ledger.health.current = 200.0;
    car.active_body_ledger.health.maximum = 200.0;

    assert!(tank.can_crush_only(&car, false));
    assert!(tank.check_for_overlap_collision(0, &mut car, false, &mut health_events));
    assert!(
        car.is_alive() && car.active_body_ledger.health.current > 0.0,
        "first overlap is 0-damage; car must not instant-squish"
    );
    assert!(
        !(car.active_body_ledger.front_crushed && car.active_body_ledger.back_crushed),
        "cars use front/back crush points, not both flags at first contact"
    );
}

#[test]
fn squish_module_crushes_default_crushable_level() {
    // C++ TEST_SQUISH / SquishCollide: crushableLevel 255 still dies, delivered
    // by the victim-owned collide module — never the physics overlap routine.
    use crate::game_logic::host_usa_pilot::HostDeathType;
    let mut vt = ThingTemplate::new("SquishTank");
    vt.add_kind_of(KindOf::Vehicle);
    vt.set_health(100.0);
    let mut tank = Object::new(vt, ObjectId(521), Team::USA);
    tank.motion.collision.crusher_level = 1;
    tank.set_orientation(0.0);
    tank.movement.velocity = glam::Vec3::new(5.0, 0.0, 0.0);
    // C++ SquishCollide.cpp:93-99 squishes only when to·vel > 0, i.e. the
    // crusher must sit behind the victim moving toward it.
    tank.set_position(glam::Vec3::new(4.0, 0.0, 0.0));
    tank.display.selection_radius = 8.0;

    let mut it = ThingTemplate::new("SquishInf");
    it.add_kind_of(KindOf::Infantry);
    it.set_health(100.0);
    let mut inf = Object::new(it, ObjectId(522), Team::GLA);
    inf.motion.collision.crushable_level = 255;
    inf.motion.collision.has_squish_collide = true;
    inf.display.selection_radius = 8.0;
    inf.set_position(glam::Vec3::new(5.0, 0.0, 0.0));

    assert!(
        !tank.can_crush_only(&inf, false),
        "TEST_CRUSH_ONLY is levels only"
    );
    assert!(
        tank.can_crush_or_squish(&inf, false),
        "TEST_CRUSH_OR_SQUISH includes SquishCollide"
    );
    assert!(!tank.ai_blocked_by(&inf, false));
    let mut logic = crate::game_logic::GameLogic::new();
    // The original crush modules. Enhanced has run_over.rs instead.
    logic.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    logic.objects.insert(ObjectId(521), tank);
    logic.objects.insert(ObjectId(522), inf);
    // Victim-side Object::onCollide walk: SquishCollide.cpp:71-101.
    logic
        .dispatch_host_collide_modules(ObjectId(522), ObjectId(521))
        .unwrap();
    let inf = logic.objects.get(&ObjectId(522)).unwrap();
    assert!(inf.status.destroyed || inf.active_body_ledger.health.current <= 0.0);
    if inf.status.destroyed {
        assert_eq!(inf.status.death_type, HostDeathType::Crushed);
    }
}

#[test]
fn crush_points_use_authored_major_radius() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // PhysicsUpdate.cpp:1490 majorRadius/2, not selection/bounding circle.
    let mut vt = ThingTemplate::new("MajorTank");
    vt.add_kind_of(KindOf::Vehicle);
    let mut tank = Object::new(vt, ObjectId(531), Team::USA);
    tank.motion.collision.crusher_level = 2;
    tank.set_orientation(0.0);
    tank.movement.velocity = glam::Vec3::new(5.0, 0.0, 0.0);
    tank.set_position(glam::Vec3::new(15.0, 0.0, 0.0));
    tank.display.selection_radius = 8.0;

    let mut ct = ThingTemplate::new("MajorCar");
    ct.geometry.geometry_info = crate::game_logic::HostGeometryInfo {
        geom_type: crate::game_logic::HostGeometryType::Box,
        is_small: true,
        height: 8.0,
        major_radius: 6.0,
        minor_radius: 4.0,
        authored: true,
    };
    let mut car = Object::new(ct, ObjectId(532), Team::Neutral);
    car.motion.collision.crushable_level = 1;
    car.motion.collision.crusher_level = 0;
    car.display.selection_radius = 20.0;
    // Crosswise crushee: front/back points sit ±offset off the crusher's ray
    // (perp 3 each) so the on-axis center wins as TOTAL_CRUSH target
    // (PhysicsUpdate.cpp:1588-1655 center-perp branch).
    car.set_orientation(std::f32::consts::FRAC_PI_2);
    car.set_position(glam::Vec3::new(10.0, 0.0, 0.0));
    car.active_body_ledger.health.current = 200.0;
    car.active_body_ledger.health.maximum = 200.0;

    assert!(tank.can_crush_only(&car, false));
    assert!(tank.check_for_overlap_collision(0, &mut car, false, &mut health_events));
    assert!(
        car.is_alive() && car.active_body_ledger.health.current > 0.0,
        "center is 5wu behind; major/2 window is 4.5wu so no HUGE crush"
    );
}

#[test]
fn overlap_crush_aims_with_facing_not_velocity() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // C++ PhysicsUpdate.cpp:1488 uses getUnitDirectionVector2D(), not velocity.
    // A tank facing +X but sliding backward must still crush along facing.
    let mut vt = ThingTemplate::new("FacingCrushTank");
    vt.add_kind_of(KindOf::Vehicle);
    let mut tank = Object::new(vt, ObjectId(541), Team::USA);
    tank.motion.collision.crusher_level = 2;
    tank.set_orientation(0.0);
    tank.movement.velocity = glam::Vec3::new(-5.0, 0.0, 0.0);
    tank.set_position(glam::Vec3::new(15.0, 0.0, 0.2));

    let mut ct = ThingTemplate::new("FacingCrushCar");
    ct.add_kind_of(KindOf::Vehicle);
    ct.geometry.geometry_info = crate::game_logic::HostGeometryInfo {
        geom_type: crate::game_logic::HostGeometryType::Box,
        is_small: true,
        height: 8.0,
        major_radius: 6.0,
        minor_radius: 4.0,
        authored: true,
    };
    let mut car = Object::new(ct, ObjectId(542), Team::Neutral);
    car.motion.collision.crushable_level = 1;
    car.motion.collision.crusher_level = 0;
    car.display.selection_radius = 10.0;
    car.set_orientation(0.0);
    car.set_position(glam::Vec3::new(10.0, 0.0, 0.0));
    car.active_body_ledger.health.current = 200.0;
    car.active_body_ledger.health.maximum = 200.0;

    assert!(tank.can_crush_only(&car, false));
    assert!(tank.check_for_overlap_collision(0, &mut car, false, &mut health_events));
    assert!(
        car.status.destroyed || car.active_body_ledger.health.current <= 0.0,
        "facing past-point must crush even when velocity points the other way"
    );
}

#[test]
fn first_crush_of_car_is_not_always_total() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // C++ PhysicsBehavior does not stamp body flags. CrushDie::onDie then
    // crushLocationCheck against both-false writes FRONT or BACK, not TOTAL.
    let mut vt = ThingTemplate::new("HalfWreckTank");
    vt.add_kind_of(KindOf::Vehicle);
    let mut tank = Object::new(vt, ObjectId(551), Team::USA);
    tank.motion.collision.crusher_level = 2;
    tank.set_orientation(0.0);
    tank.movement.velocity = glam::Vec3::new(5.0, 0.0, 0.0);
    tank.set_position(glam::Vec3::new(15.0, 0.0, 0.2));

    let mut ct = ThingTemplate::new("HalfWreckCar");
    ct.add_kind_of(KindOf::Vehicle);
    ct.geometry.geometry_info = crate::game_logic::HostGeometryInfo {
        geom_type: crate::game_logic::HostGeometryType::Box,
        is_small: true,
        height: 8.0,
        major_radius: 6.0,
        minor_radius: 4.0,
        authored: true,
    };
    let mut car = Object::new(ct, ObjectId(552), Team::Neutral);
    car.motion.collision.crushable_level = 1;
    car.motion.collision.crusher_level = 0;
    car.display.selection_radius = 10.0;
    car.set_orientation(0.0);
    car.set_position(glam::Vec3::new(10.0, 0.0, 0.0));
    car.active_body_ledger.health.current = 200.0;
    car.active_body_ledger.health.maximum = 200.0;

    assert!(tank.check_for_overlap_collision(0, &mut car, false, &mut health_events));
    assert!(car.status.destroyed || car.active_body_ledger.health.current <= 0.0);
    assert!(
        car.active_body_ledger.front_crushed && !car.active_body_ledger.back_crushed,
        "first crush must be FRONT wreck, not TOTAL (front={} back={})",
        car.active_body_ledger.front_crushed,
        car.active_body_ledger.back_crushed
    );
}
