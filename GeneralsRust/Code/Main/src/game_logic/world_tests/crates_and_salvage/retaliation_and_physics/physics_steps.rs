use super::*;

#[test]
fn physics_get_mass_adds_contained_riders() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut hull_t = ThingTemplate::new("ChinookHull");
    hull_t.add_kind_of(KindOf::Vehicle);
    let hid = ObjectId(7701);
    let mut hull = Object::new(hull_t, hid, Team::USA);
    hull.motion.physics.physics_mass = 50.0;
    hull.transit.passengers.max_transport = 8;
    hull.set_position(Vec3::ZERO);
    logic.objects.insert(hid, hull);

    let mut rider_t = ThingTemplate::new("RangerRider");
    rider_t.add_kind_of(KindOf::Infantry);
    let rid = ObjectId(7702);
    let mut rider = Object::new(rider_t, rid, Team::USA);
    rider.motion.physics.physics_mass = 25.0;
    logic.objects.insert(rid, rider);

    {
        let h = logic.objects.get_mut(&hid).unwrap();
        assert!(h.add_occupant(rid));
        assert!(
            (h.physics_get_mass() - 50.0).abs() < 1e-3,
            "cache stale until sync"
        );
    }
    logic.sync_contained_items_mass(hid);
    let loaded = logic.objects.get(&hid).unwrap().physics_get_mass();
    assert!(
        (loaded - 75.0).abs() < 1e-3,
        "loaded hull must include rider mass, got {loaded}"
    );
    logic.tick_physics_collisions_all();
    let after_tick = logic.objects.get(&hid).unwrap().physics_get_mass();
    assert!((after_tick - 75.0).abs() < 1e-3);
}

#[test]
fn highest_layer_surface_falls_back_to_ground() {
    use crate::game_logic::{KindOf, LocomotorBehaviorZ, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut template =
        game_engine::common::ini::ini_locomotor::LocomotorTemplate::new("TypedEmptyLayer".into());
    template
        .surfaces
        .add_surface(game_engine::common::ini::ini_locomotor::LocomotorSurfaceTypeMask::AIR);
    template.appearance = game_engine::common::ini::ini_locomotor::LocomotorAppearance::Hover;
    template.behavior_z =
        game_engine::common::ini::ini_locomotor::LocomotorBehaviorZ::SmoothRelativeToHighestLayer;
    template.preferred_height = 10.;
    template.lift = 1.;
    template.lift_damaged = 1.;
    let binding =
        generals_sim::object::locomotor_definition::admit_locomotor_definition(&template)
            .unwrap();
    let mut world = GameLogic::new();
    let mut actor = ThingTemplate::new("FlyerLayer");
    actor.add_kind_of(KindOf::Aircraft);
    let id = ObjectId(7703);
    let mut object = Object::new(actor, id, Team::USA);
    crate::game_logic::locomotor_bootstrap::apply_host_locomotor_binding(&mut object, &binding);
    object.motion.surface.ground_height = 3.;
    object.set_position(Vec3::new(0., 4., 0.));
    world.objects.insert(id, object);
    let view = crate::game_logic::game_logic::FlightTerrainView {
        logical: None,
        grid: &world.pathfinding_system.grid,
        terrain: None,
    };
    let surface = view.highest_surface(world.objects.get(&id).unwrap());
    assert!(
        (surface - 3.).abs() < 0.001,
        "empty receiving layer view keeps explicit owned ground observation, got {surface}"
    );
    let frame = world.timing.frame;
    let object = world.objects.get_mut(&id).unwrap();
    assert!(object.handle_behavior_z_with_highest_surface(3., None, surface, frame));
    assert_eq!(
        object.get_position().y,
        4.,
        "force admission cannot advance pose"
    );
    assert_eq!(
        object.motion.locomotor.loco_behavior_z,
        LocomotorBehaviorZ::SmoothRelativeToHighestLayer
    );
}

#[test]
fn group_speed_factor_caps_do_locomotor_speed() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut t = ThingTemplate::new("FastForm");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(7704), Team::USA);
    o.movement.max_speed = 40.0;
    o.motion.locomotor.group_speed_factor = 0.5;
    let capped = o.apply_do_locomotor_blocked_speed(40.0);
    assert!(
        (capped - 20.0).abs() < 1e-3,
        "formation desired speed must scale, got {capped}"
    );
}

#[test]
fn loco_turn_modulates_speed() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("LocoTank");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(951), Team::USA);
    o.set_position(Vec3::ZERO);
    o.set_orientation(0.0); // face +X
    o.movement.max_speed = 30.0;
    o.movement.acceleration = 1000.0;
    o.movement.turn_rate = 0.5; // slow turn
    // Goal behind / to the side → large rel angle → reduced goal speed.
    o.movement.target_position = Some(Vec3::new(0.0, 0.0, 100.0)); // +Z, 90 deg turn
    let yaw0 = o.get_orientation();
    o.update_movement(
        1.0 / 30.0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        0,
    );
    // 90° goal: treads residual clamps goal_speed via angleCoeff → near-zero thrust
    // while turning; orientation should advance toward +Z.
    let spd = o.movement.velocity.length();
    assert!(
        spd < 5.0,
        "hard turn should nearly zero goal_speed, spd={spd}"
    );
    assert!(
        (o.get_orientation() - yaw0).abs() > 1e-4,
        "should begin turning toward goal"
    );
}

#[test]
fn loco_set_physics_options_sticks_infantry() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    let mut t = ThingTemplate::new("LocoInf");
    t.add_kind_of(KindOf::Infantry);
    let mut o = Object::new(t, ObjectId(952), Team::USA);
    crate::fixture_content::locomote(
        &mut o,
        &[
            "Surfaces = GROUND",
            "Extra2DFriction = 0.2",
            "Apply2DFrictionWhenAirborne = Yes",
        ],
    );
    o.motion.physics_motion.stick_to_ground = true;
    o.set_locomotor_physics_options();
    assert!(o.motion.physics_motion.stick_to_ground);
    assert!((o.motion.physics_motion.extra_friction - 0.2).abs() < 1e-6);
    assert!(o.motion.physics_motion.apply_friction_2d_when_airborne);
    let mut loose = Object::new(ThingTemplate::new("LocoInfLoose"), ObjectId(953), Team::USA);
    loose.template_mut().add_kind_of(KindOf::Infantry);
    loose.motion.physics_motion.stick_to_ground = false;
    loose.set_locomotor_physics_options();
    assert!(
        !loose.motion.physics_motion.stick_to_ground,
        "StickToGround = No must survive setPhysicsOptions"
    );
}

#[test]
fn apply_motive_force_arms_lateral_window() {
    use crate::game_logic::{
        KindOf, MOTIVE_FRAMES_RESIDUAL, Object, ObjectId, Team, ThingTemplate,
    };
    use glam::Vec3;
    assert_eq!(MOTIVE_FRAMES_RESIDUAL, 10);
    let mut t = ThingTemplate::new("MotF");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(941), Team::USA);
    o.set_orientation(0.0);
    o.motion.physics.physics_mass = 1.0;
    // Motive force applies full forward push then arms motive.
    o.apply_motive_force(Vec3::new(10.0, 0.0, 0.0), 0);
    assert_eq!(o.motion.physics.motive_force_expires, MOTIVE_FRAMES_RESIDUAL);
    o.apply_pending_velocity_change();
    assert!(o.movement.velocity.x > 1.0);
    // While motive, lateral-only on subsequent apply_physics_force.
    let vx_before = o.movement.velocity.x;
    o.apply_physics_force(Vec3::new(5.0, 0.0, 0.0), 0); // forward stripped
    o.apply_pending_velocity_change();
    assert!(
        (o.movement.velocity.x - vx_before).abs() < 1e-3,
        "forward force while motive should be stripped"
    );
}

#[test]
fn reset_dynamic_physics_clears_motion_without_clearing_motive_deadline() {
    use crate::game_logic::{KindOf, Object, ObjectId, PhysicsTurningType, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Rst");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(942), Team::USA);
    o.movement.velocity = Vec3::new(1.0, 2.0, 3.0);
    o.motion.physics.pending_velocity_change = Vec3::ONE;
    o.motion.shock.yaw_rate = 0.5;
    o.motion.physics.physics_turning = PhysicsTurningType::TurnPositive;
    o.set_orientation(0.0);
    // PhysicsUpdate.cpp:389-399, 403-418: reset clears motion and
    // turning, but the existing motive deadline remains in force.
    o.apply_motive_force(Vec3::ZERO, 100);
    o.reset_dynamic_physics();
    assert_eq!(o.movement.velocity, Vec3::ZERO);
    assert_eq!(o.motion.physics.pending_velocity_change, Vec3::ZERO);
    assert_eq!(o.motion.shock.yaw_rate, 0.0);
    assert_eq!(o.motion.physics.physics_turning, PhysicsTurningType::TurnNone);
    o.apply_physics_force(Vec3::new(5.0, 0.0, 0.0), 101);
    assert_eq!(o.motion.physics.pending_velocity_change, Vec3::ZERO, "active motive rejects forward force");
    o.apply_physics_force(Vec3::new(5.0, 0.0, 0.0), 110);
    assert!(o.motion.physics.pending_velocity_change.x > 0.0, "forward force resumes at expiry");
}

#[test]
fn motion_step_kills_when_resting() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("RestKill");
    t.add_kind_of(KindOf::Infantry);
    let mut o = Object::new(t, ObjectId(943), Team::USA);
    // Already settled on ground with near-zero velocity (C++ isVerySmall3D).
    o.set_position(Vec3::new(0.0, 0.0, 0.0));
    o.movement.velocity = Vec3::ZERO;
    o.status.airborne_target = false;
    o.motion.physics_motion.was_airborne_last_frame = false;
    o.motion.collision.kill_when_resting_on_ground = true;
    o.motion.collision.immune_to_falling_damage = true;
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let _ = o.tick_physics_motion_step(0, 0.0, &mut health_events);
    assert!(
        o.status.destroyed || !o.is_alive(),
        "killWhenRestingOnGround should kill settled infantry"
    );
}

#[test]
fn tick_physics_motion_step_clamps_ground() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Mot");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(931), Team::USA);
    o.set_position(Vec3::new(0.0, 1.0, 0.0));
    o.movement.velocity = Vec3::new(0.0, -90.0, 0.0); // 3 world units down in one tick
    o.motion.shock.allow_bounce = true;
    o.motion.physics_motion.original_allow_bounce = false;
    o.motion.physics_motion.was_airborne_last_frame = true;
    o.motion.collision.immune_to_falling_damage = true; // isolate clamp
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let bounced = o.tick_physics_motion_step(0, 0.0, &mut health_events);
    assert!(
        (o.get_position().y - 0.0).abs() < 1e-4,
        "y={}",
        o.get_position().y
    );
    // Falling into ground with allow bounce should produce bounce force path.
    assert!(
        bounced,
        "expected bounce force when crossing ground with ALLOW_BOUNCE"
    );
    // C++ PhysicsBehavior::handleBounce applies an upward force; the next
    // PhysicsUpdate integrates it into velocity.
    assert!(
        o.motion.physics.pending_velocity_change.y > 0.0,
        "ground bounce must push the body back up, accel={:?}",
        o.motion.physics.pending_velocity_change
    );
}

#[test]
fn compute_ground_bounce_force_rights_tilted_unflipped_body() {
    // Leftover handle_bounce + update_simple zero pitch/roll on
    // every vz<0 bounce, not only when the body is already flipped.
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::{Mat4, Vec3};
    let mut t = ThingTemplate::new("TiltBounce");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(944), Team::USA);
    o.set_position(Vec3::new(0.0, 2.0, 0.0));
    o.movement.velocity = Vec3::new(0.0, -4.0, 0.0);
    o.motion.shock.allow_bounce = true;
    o.motion.physics_motion.original_allow_bounce = true;
    let pos = o.get_position();
    let yaw = o.get_orientation();
    o.set_transform_matrix(
        Mat4::from_translation(pos)
            * Mat4::from_rotation_y(yaw)
            * Mat4::from_rotation_z(std::f32::consts::FRAC_PI_4),
    );
    let up_before = o.physics_transform_up_y();
    assert!(
        up_before > 0.0 && up_before < 0.95,
        "precondition: tilted but not flipped, up_y={up_before}"
    );
    let force = o.compute_ground_bounce_force(2.0, -0.1, 0.0);
    assert!(force.is_some(), "hq-9r1qm: bounce force must fire");
    let up_after = o.physics_transform_up_y();
    assert!(
        (up_after - 1.0).abs() < 1e-4,
        "hq-9r1qm: tilted wreck must right to yaw-only, up_y={up_after}"
    );
}

#[test]
fn tick_physics_does_not_apply_per_second_velocity_while_marching() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("March");
    t.add_kind_of(KindOf::Infantry);
    let mut o = Object::new(t, ObjectId(933), Team::USA);
    o.set_position(Vec3::new(0.0, 0.0, 0.0));
    o.movement.velocity = Vec3::new(30.0, 0.0, 0.0); // units/second
    o.movement.target_position = Some(Vec3::new(100.0, 0.0, 0.0));
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let _ = o.tick_physics_motion_step(0, 0.0, &mut health_events);
    assert!(
        o.get_position().x.abs() < 1e-3,
        "marching unit must not get pos+=v per-frame; x={}",
        o.get_position().x
    );
}

#[test]
fn tick_physics_motion_step_flying_aircraft_without_lift_falls() {
    use crate::game_logic::{KindOf, LocomotorBehaviorZ, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("RaptorFall");
    t.add_kind_of(KindOf::Aircraft);
    let mut o = Object::new(t, ObjectId(934), Team::USA);
    o.set_position(Vec3::new(0.0, 20.0, 0.0));
    o.movement.velocity = Vec3::ZERO;
    o.status.airborne_target = true;
    o.motion.physics_motion.allow_to_fall = false;
    o.motion.shock.was_airborne = false;
    o.motion.locomotor.max_lift = 0.0;
    o.motion.locomotor.loco_behavior_z = LocomotorBehaviorZ::SurfaceRelativeHeight;
    o.active_body_ledger.health.current = 0.0;
    assert!(o.host_skip_dead_locomotor());
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let _ = o.tick_physics_motion_step(0, 0.0, &mut health_events);
    assert!(
        o.movement.velocity.y < -0.01,
        "lose-lift aircraft must get leftover gravity; vel.y={}",
        o.movement.velocity.y
    );
    assert!(
        o.get_position().y < 20.0,
        "lose-lift aircraft must fall; y={}",
        o.get_position().y
    );
}

#[test]
fn stick_to_ground_snaps_when_not_falling() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut t = ThingTemplate::new("Stick");
    t.add_kind_of(KindOf::Infantry);
    let mut o = Object::new(t, ObjectId(932), Team::USA);
    o.set_position(Vec3::new(0.0, 1.5, 0.0));
    o.movement.velocity = Vec3::ZERO;
    o.motion.physics_motion.stick_to_ground = true;
    o.motion.physics_motion.allow_to_fall = false;
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let _ = o.tick_physics_motion_step(0, 0.0, &mut health_events);
    assert!((o.get_position().y - 0.0).abs() < 1e-4);
}

/// C++ PartitionFilterRepulsor::allow (PartitionManager.cpp:4985-5022):
/// Relationship (not team label) must be ENEMIES, KINDOF_INERT rejects,
/// structures only if able-to-attack. hq-2qedt.48.
#[test]
fn repulsor_filter_rejects_inert_and_uses_relationship_not_team_like_cpp() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate, Weapon};
    use game_engine::common::game_common::Relationship;
    let mut logic = GameLogic::new();
    logic.set_enable_repulsors(true);
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "P0", true));
    logic.add_player(crate::game_logic::Player::new(1, Team::GLA, "P1", false));
    logic.get_player_mut(0).unwrap().set_map_relationship(1, Relationship::Enemies);
    logic.get_player_mut(1).unwrap().set_map_relationship(0, Relationship::Enemies);

    let mut ct = ThingTemplate::new("RepVictim");
    ct.add_kind_of(KindOf::Infantry);
    ct.add_kind_of(KindOf::CanBeRepulsed);
    let me = ObjectId(4801);
    let mut o = Object::new(ct, me, Team::USA);
    o.owner_player_id = Some(0);
    logic.objects.insert(me, o);

    let armed = |name: &str, id: ObjectId, team: Team, kinds: &[KindOf]| {
        let mut t = ThingTemplate::new(name);
        for k in kinds {
            t.add_kind_of(*k);
        }
        let mut o = Object::new(t, id, team);
        o.owner_player_id = Some(1);
        o.set_position(glam::Vec3::new(50.0, 0.0, 0.0));
        crate::fixture_content::arm_with_stats(
            &mut o,
            crate::game_logic::Weapon {
                range: 40.0,
                ..Default::default()
            },
        );
        o
    };

    // Enemy INERT able-to-attack object must not repulse.
    let inert = ObjectId(4802);
    logic.objects.insert(
        inert,
        armed("RepInert", inert, Team::GLA, &[KindOf::Infantry, KindOf::Inert]),
    );
    assert!(logic.objects[&inert].can_attack());
    assert_eq!(
        logic.object_relationship(&logic.objects[&me], &logic.objects[&inert]),
        Relationship::Enemies
    );
    assert!(
        logic.find_closest_repulsor(me, 300.0).is_none(),
        "KINDOF_INERT enemy must not repulse (PartitionManager.cpp:5011)"
    );
    logic.objects.remove(&inert);

    // Enemy by relationship though sharing the Team label → repulses.
    let same_label = ObjectId(4803);
    logic.objects.insert(
        same_label,
        armed("RepSameLabel", same_label, Team::USA, &[KindOf::Infantry]),
    );
    assert_eq!(
        logic.find_closest_repulsor(me, 300.0).map(|(id, _)| id),
        Some(same_label),
        "relationship ENEMIES, not team label, gates repulse"
    );
    logic.objects.remove(&same_label);

    // Unarmed enemy structure does not repulse.
    let mut st = ThingTemplate::new("RepBldg");
    st.add_kind_of(KindOf::Structure);
    let bldg = ObjectId(4804);
    let mut b = Object::new(st, bldg, Team::GLA);
    b.owner_player_id = Some(1);
    b.set_position(glam::Vec3::new(50.0, 0.0, 0.0));
    logic.objects.insert(bldg, b);
    assert!(logic.find_closest_repulsor(me, 300.0).is_none());
}

#[test]
fn private_face_uses_cpp_is_mobile_gate_not_can_move() {
    use crate::game_logic::{AIState, KindOf, Object, ObjectAudio, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = GameLogic::new();
    let mut vt = ThingTemplate::new("FgV");
    vt.add_kind_of(KindOf::Infantry);
    let vid = ObjectId(1391);
    logic.objects.insert(vid, {
        let mut o = Object::new(vt, vid, Team::GLA);
        o.set_position(Vec3::new(0.0, 0.0, 10.0));
        o
    });
    let mk = |id: u32, kind: KindOf| {
        let mut t = ThingTemplate::new("FgA");
        t.add_kind_of(kind);
        let mut o = Object::new(t, ObjectId(id), Team::USA);
        o.set_position(Vec3::ZERO);
        o
    };
    // Deployed infantry: can_move()==false, C++ isMobile()==true -> faces.
    let dep = ObjectId(1392);
    let mut o = mk(1392, KindOf::Infantry);
    o.set_status_deployed(true);
    assert!(!o.can_move() && o.is_mobile_for_ai_command());
    logic.objects.insert(dep, o);
    assert!(logic.private_face_object(dep, vid));
    assert_eq!(logic.objects[&dep].ai_state(), AIState::FacingObject);
    assert!(logic.private_face_position(dep, Vec3::new(5.0, 0.0, 0.0)));
    assert_eq!(logic.objects[&dep].ai_state(), AIState::FacingPosition);
    // Capturing: C++ privateFace* does not refuse.
    let cap = ObjectId(1393);
    logic.objects.insert(cap, mk(1393, KindOf::Infantry));
    {
        let GameLogic { objects, queued_audio_events, .. } = &mut logic;
        objects
            .get_mut(&cap)
            .unwrap()
            .set_ai_state(AIState::Capturing, 0, &mut ObjectAudio::queue(queued_audio_events));
    }
    assert!(logic.private_face_object(cap, vid));
    assert_eq!(logic.objects[&cap].ai_state(), AIState::FacingObject);
    // KINDOF_IMMOBILE still refused.
    let imm = ObjectId(1394);
    logic.objects.insert(imm, mk(1394, KindOf::Immobile));
    assert!(!logic.private_face_object(imm, vid));
    assert!(!logic.private_face_position(imm, Vec3::ONE));
}

#[test]
fn thrust_and_non_thrust_surface_relative_lift_produce_same_altitude_delta() {
    use crate::game_logic::{
        KindOf, LocomotorAppearance, LocomotorBehaviorZ, Object, ObjectId, Team, ThingTemplate,
    };
    use glam::Vec3;

    let make = |id: u32, appearance: LocomotorAppearance| {
        let mut t = ThingTemplate::new("LiftParity");
        t.add_kind_of(KindOf::Vehicle);
        let mut o = Object::new(t, ObjectId(id), Team::USA);
        let mut binding = crate::game_logic::locomotor_bootstrap::fixture_locomotor_binding(
            "BasicHumanLocomotor",
        )
        .expect("fixture locomotor");
        std::sync::Arc::make_mut(&mut binding).max_lift = 3.0;
        std::sync::Arc::make_mut(&mut binding).max_lift_damaged = 3.0;
        o.motion.locomotor.selected_locomotor_definition = Some(binding);
        o.motion.locomotor.loco_appearance = appearance;
        o.motion.locomotor.loco_behavior_z = LocomotorBehaviorZ::SurfaceRelativeHeight;
        o.motion.locomotor.loco_preferred_height = 50.0;
        o.motion.locomotor.loco_preferred_height_damping = 1.0;
        o.motion.locomotor.max_lift = 3.0;
        o.motion.locomotor.speed_limit_z = 20.0;
        o.motion.physics.physics_mass = 2.0;
        o.set_position(Vec3::new(0.0, 10.0, 0.0));
        o.movement.velocity = Vec3::ZERO;
        o
    };

    let mut thrust = make(9901, LocomotorAppearance::Thrust);
    let mut hover = make(9902, LocomotorAppearance::Hover);

    assert!(thrust.handle_behavior_z(0.0, None, 0));
    assert!(hover.handle_behavior_z(0.0, None, 0));

    let mut events = crate::game_logic::HostHealthEvents::default();
    let _ = thrust.tick_physics_motion_step(0, 0.0, &mut events);
    let _ = hover.tick_physics_motion_step(0, 0.0, &mut events);

    assert!(
        thrust.get_position().y > 10.0 && hover.get_position().y > 10.0,
        "both appearances must gain altitude when below preferred height (thrust={}, hover={})",
        thrust.get_position().y,
        hover.get_position().y
    );
    assert!(
        (thrust.get_position().y - hover.get_position().y).abs() < 1e-4,
        "thrust y={} must equal hover y={} after one lift+physics frame",
        thrust.get_position().y,
        hover.get_position().y
    );
}

/// cnc-5id7: Ground appearances (Legs/Treads/Wheels/Other) must always scrub
/// horizontal velocity on maintain even when BehaviorZ is non-default.
#[test]
fn maintain_scrubs_ground_appearance_even_with_non_default_behavior_z() {
    use crate::game_logic::{
        KindOf, LocomotorAppearance, LocomotorBehaviorZ, Object, ObjectId, Team, ThingTemplate,
    };
    use glam::Vec3;
    let mut t = ThingTemplate::new("GroundSurfaceRel");
    t.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(t, ObjectId(9903), Team::USA);
    o.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    o.motion.locomotor.loco_behavior_z = LocomotorBehaviorZ::SurfaceRelativeHeight;
    o.movement.velocity = Vec3::new(8.0, 0.0, -4.0);
    o.motion.physics.motive_force_expires = 10;
    let _ = o.loco_maintain_current_position(0.0, 1.0 / 30.0, 0);
    assert!(
        o.movement.velocity.x.abs() < 1e-5 && o.movement.velocity.z.abs() < 1e-5,
        "ground appearance with SurfaceRelativeHeight must still scrub 2D vel, got {:?}",
        o.movement.velocity
    );
}

/// cnc-s2dy: fixInvalidPosition uses C++ 3x3 vote, already-leaving veto (>0.25),
/// extra sqrt(-dot)*mass push, does not skip Aircraft, and leaves force pending.
#[test]
fn fix_invalid_position_matches_cpp_3x3_veto_and_pending_accel() {
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;

    // Aircraft is not exempt in C++ (only Dozer is).
    let mut t = ThingTemplate::new("AirUnstick");
    t.add_kind_of(KindOf::Aircraft);
    let mut o = Object::new(t, ObjectId(9904), Team::USA);
    o.motion.physics.physics_mass = 5.0;
    o.motion.surface.cell_is_cliff = true;
    o.set_orientation(0.0); // facing +X, so forward half-plane (+X) is invalid.

    // Already leaving (-X velocity => dot > 0.25) -> vetoed!
    o.movement.velocity = Vec3::new(-2.0, 0.0, 0.0);
    assert!(
        !o.fix_invalid_position(0),
        "already-leaving unit must be vetoed by dot > 0.25"
    );
    assert_eq!(o.motion.physics.pending_velocity_change, Vec3::ZERO);

    // Moving into invalid (+X velocity => dot < 0) -> applies extra sqrt(-dot)*mass + correction
    // as pending acceleration (velocity unchanged until physics tick).
    o.movement.velocity = Vec3::new(4.0, 0.0, 0.0);
    assert!(o.fix_invalid_position(0));
    assert_eq!(
        o.movement.velocity,
        Vec3::new(4.0, 0.0, 0.0),
        "fixInvalidPosition must leave force pending on pending_velocity_change, not integrate immediately"
    );
    // 3x3 vote on x>=0 invalid yields dx_acc = -3 => correction.x = -3*mass/5 = -3,
    // plus extra push -sqrt(4)*mass = -10 => total force.x = -13, accel.x = -13/5 = -2.6.
    assert!(
        (o.motion.physics.pending_velocity_change.x - (-2.6)).abs() < 1e-4,
        "expected accel.x = -2.6, got {}",
        o.motion.physics.pending_velocity_change.x
    );
}

#[test]
fn velocity_addition_and_blocking_report_current_speed() {
    use crate::game_logic::{Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut o = Object::new(ThingTemplate::new("Velocity"), ObjectId(9905), Team::USA);
    o.movement.velocity = Vec3::new(3., 0., 4.);
    assert_eq!(o.velocity_magnitude(), 5.);
    o.add_velocity(Vec3::new(3., 12., 4.));
    assert_eq!(o.velocity_magnitude(), 244.0_f32.sqrt());
    o.motion.blocking.is_blocked = true;
    o.motion.blocking.cur_max_blocked_speed = 5.;
    o.apply_blocked_speed_cap();
    assert_eq!(o.movement.velocity, Vec3::new(3., 12., 4.));
    assert_eq!(o.velocity_magnitude(), 13.);
    o.add_velocity(Vec3::splat(f32::MAX));
    assert_eq!(o.movement.velocity, Vec3::new(3., 12., 4.));
}

#[test]
fn invalid_forces_preserve_valid_motion_and_control() {
    use crate::game_logic::{Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut o = Object::new(ThingTemplate::new("Forces"), ObjectId(9906), Team::USA);
    o.motion.physics.physics_mass = 0.5;
    o.apply_physics_force(Vec3::Y, 0);
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX, 1.0e19] {
        let force = Vec3::new(1., value, 1.);
        o.apply_physics_force(force, 0);
        o.apply_motive_force(force, 0);
        assert!(!o.apply_shock_wave_impulse(force));
        assert_eq!(o.motion.physics.pending_velocity_change, Vec3::Y * 2.);
        assert!(!o.is_motive(0) && !o.is_shock_stunned());
    }
    o.apply_pending_velocity_change();
    assert_eq!(o.movement.velocity, Vec3::Y * 2.);
}

#[test]
fn forward_speed_ignores_diagonal_slip_and_vertical_motion() {
    use crate::game_logic::{Object, ObjectId, Team, ThingTemplate};
    use glam::Vec3;
    let mut o = Object::new(ThingTemplate::new("Slip"), ObjectId(9907), Team::USA);
    o.set_orientation(std::f32::consts::FRAC_PI_4);
    let dir = o.unit_direction_vector_2d();
    let slip = Vec3::new(-dir.y, 9., dir.x);
    for speed in [-20., 0., 20.] {
        o.movement.velocity = Vec3::new(dir.x, 0., dir.y) * speed + slip * 12.;
        assert!((o.forward_speed_2d() - speed).abs() < 0.001);
    }
}
