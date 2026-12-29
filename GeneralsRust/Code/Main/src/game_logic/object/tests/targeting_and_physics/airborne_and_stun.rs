use super::*;

#[test]
fn scrub_velocity_and_structure_stiffness_bounce() {
    use crate::game_logic::host_partition_collision_physics_residual::{
        clamp_structure_stiffness, parachute_bounce_out_distance,
        PHYSICS_STRUCTURE_STIFFNESS_DEFAULT,
    };
    let mut tmpl = ThingTemplate::new("ScrubVic");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(tmpl, ObjectId(71), Team::USA);
    o.movement.velocity = glam::Vec3::new(10.0, 0.0, 0.0);
    o.scrub_velocity_2d(5.0);
    assert!((o.movement.velocity.x - 5.0).abs() < 1e-3);
    assert!(o.movement.velocity.z.abs() < 1e-5);
    o.scrub_velocity_2d(0.0);
    assert_eq!(o.movement.velocity.x, 0.0);

    o.movement.velocity = glam::Vec3::new(0.0, -8.0, 0.0);
    o.scrub_velocity_vertical(-3.0);
    assert!((o.movement.velocity.y - (-3.0)).abs() < 1e-5);

    // Parachute bounce out.
    o.set_position(glam::Vec3::new(0.0, 5.0, 0.0));
    o.movement.velocity = glam::Vec3::new(4.0, -1.0, 0.0);
    o.apply_parachute_building_bounce_out(glam::Vec3::new(10.0, 5.0, 0.0), 20.0);
    assert!(o.get_position().x < 0.0, "pushed away from building +X");
    assert_eq!(o.movement.velocity.x, 0.0);
    assert_eq!(o.movement.velocity.z, 0.0);
    assert!((parachute_bounce_out_distance(20.0) - 2.0).abs() < 1e-6);

    // Structure stiffness bounce.
    o.set_position(glam::Vec3::new(0.0, 2.0, 0.0));
    o.movement.velocity = glam::Vec3::new(6.0, -2.0, 0.0);
    o.motion.physics.physics_mass = 2.0;
    o.motion.physics.contained_items_mass = 0.5;
    let f = o.apply_structure_stiffness_bounce(glam::Vec3::new(5.0, 2.0, 0.0), 0);
    assert!(f.x < 0.0, "push back -X force={f:?}");
    assert_eq!(o.movement.velocity, glam::Vec3::ZERO);
    assert!(
        o.motion.physics.pending_velocity_change.abs_diff_eq(f / o.physics_get_mass(), 1e-4),
        "pending accel={:?} force={f:?} mass={}",
        o.motion.physics.pending_velocity_change,
        o.physics_get_mass()
    );
    assert!((clamp_structure_stiffness(0.5) - 0.5).abs() < 1e-6);
}

#[test]
fn wall_rebound_uses_a_world_speed_floor_before_stiffness() {
    use glam::Vec3;

    for (speed, expected) in [(0., 0.1), (0.05, 0.1), (0.2, 0.1), (0.6, 0.3)] {
        let mut body = Object::new(ThingTemplate::new("WallProbe"), ObjectId(72), Team::USA);
        body.motion.physics.physics_mass = 4.;
        body.motion.physics.physics_rules.structure_stiffness = 0.5;
        body.set_position(Vec3::ZERO);
        body.set_physical_velocity(Vec3::X * speed);
        body.apply_structure_stiffness_bounce(Vec3::X * 5., 1);
        assert_eq!(body.physical_velocity(), Vec3::ZERO);
        body.apply_pending_velocity_change();
        assert!(body.physical_velocity().abs_diff_eq(Vec3::NEG_X * expected, 1e-6));
    }
}

#[test]
fn vehicle_crash_into_structure() {
    use crate::game_logic::host_partition_collision_physics_residual::{
        vehicle_crash_destroys_vehicle, vehicle_crash_weapon_name, VehicleCrashImmobileOutcome,
        PHYSICS_VEHICLE_CRASHES_INTO_BUILDING_WEAPON,
    };
    let mut vt = ThingTemplate::new("CrashVic");
    vt.add_kind_of(KindOf::Vehicle);
    let mut v = Object::new(vt, ObjectId(51), Team::USA);
    v.set_position(glam::Vec3::new(0.0, 5.0, 0.0));
    v.set_velocity_per_tick(glam::Vec3::new(0.0, -3.0, 0.0));

    let mut st = ThingTemplate::new("CrashBldg");
    st.add_kind_of(KindOf::Structure);
    st.add_kind_of(KindOf::Immobile);
    let s = Object::new(st, ObjectId(52), Team::China);

    let o = v.evaluate_vehicle_crash_into(&s);
    assert_eq!(o, VehicleCrashImmobileOutcome::DestroyWithBuildingWeapon);
    assert!(vehicle_crash_destroys_vehicle(o));
    assert_eq!(
        vehicle_crash_weapon_name(o),
        Some(PHYSICS_VEHICLE_CRASHES_INTO_BUILDING_WEAPON)
    );

    // On the ground C++ zeros delta.z, so a rising velocity does not crash.
    v.set_position(glam::Vec3::ZERO);
    v.movement.velocity.y = 2.0;
    assert_eq!(
        v.evaluate_vehicle_crash_into(&s),
        VehicleCrashImmobileOutcome::None
    );

    // Tossed infantry/debris: destroyObject, no crash weapon.
    let mut it = ThingTemplate::new("TossedRanger");
    it.add_kind_of(KindOf::Infantry);
    let mut inf = Object::new(it, ObjectId(53), Team::USA);
    inf.set_position(glam::Vec3::new(0.0, 5.0, 0.0));
    inf.set_velocity_per_tick(glam::Vec3::new(0.0, -3.0, 0.0));
    let io = inf.evaluate_vehicle_crash_into(&s);
    assert_eq!(io, VehicleCrashImmobileOutcome::DestroyWithoutWeapon);
    assert!(vehicle_crash_destroys_vehicle(io));
    assert!(vehicle_crash_weapon_name(io).is_none());
}

#[test]
fn kill_when_resting_and_bounce_land() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let mut tmpl = ThingTemplate::new("RestKillVic");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(tmpl, ObjectId(41), Team::USA);
    o.motion.collision.kill_when_resting_on_ground = true;
    o.motion.shock.stun_frames = 5;
    o.set_position(glam::Vec3::ZERO);
    o.movement.velocity = glam::Vec3::ZERO;
    assert!(o.maybe_kill_when_resting_on_ground(0, &mut health_events));
    assert!(o.status.destroyed);

    // Drone alive with KINDOF_DRONE does not kill (name substring is not the gate).
    let mut td = ThingTemplate::new("CombatDrone");
    td.add_kind_of(KindOf::Vehicle);
    td.add_kind_of(KindOf::Drone);
    let mut d = Object::new(td, ObjectId(42), Team::USA);
    d.motion.collision.kill_when_resting_on_ground = true;
    d.motion.shock.stun_frames = 5;
    d.set_position(glam::Vec3::ZERO);
    d.movement.velocity = glam::Vec3::ZERO;
    assert!(!d.maybe_kill_when_resting_on_ground(0, &mut health_events));
    assert!(!d.status.destroyed);
    // Unmanned drone does kill.
    d.status.disabled.unmanned = true;
    assert!(d.maybe_kill_when_resting_on_ground(0, &mut health_events));
    assert!(d.status.destroyed);

    // KINDOF_DRONE without "drone" in the name is still spared.
    let mut tu = ThingTemplate::new("AmericaVehicleComanche");
    tu.add_kind_of(KindOf::Drone);
    let mut u = Object::new(tu, ObjectId(44), Team::USA);
    u.motion.collision.kill_when_resting_on_ground = true;
    u.set_position(glam::Vec3::ZERO);
    u.movement.velocity = glam::Vec3::ZERO;
    assert!(!u.maybe_kill_when_resting_on_ground(0, &mut health_events));
    // Name contains "drone" but no KINDOF_DRONE → kill.
    let mut tn = ThingTemplate::new("FakeDroneProp");
    tn.add_kind_of(KindOf::Vehicle);
    let mut n = Object::new(tn, ObjectId(45), Team::USA);
    n.motion.collision.kill_when_resting_on_ground = true;
    n.set_position(glam::Vec3::ZERO);
    n.movement.velocity = glam::Vec3::ZERO;
    assert!(n.maybe_kill_when_resting_on_ground(0, &mut health_events));

    // Bounce land event on airborne ground hit.
    let mut tb = ThingTemplate::new("BounceSnd");
    tb.add_kind_of(KindOf::Vehicle);
    let mut b = Object::new(tb, ObjectId(43), Team::USA);
    b.motion.shock.stun_frames = 30;
    b.motion.shock.allow_bounce = false;
    b.motion.shock.was_airborne = true;
    b.set_position(glam::Vec3::new(0.0, 3.0, 0.0));
    b.set_velocity_per_tick(glam::Vec3::new(0.0, -5.0, 0.0));
    b.motion.collision.immune_to_falling_damage = true; // isolate bounce event
    for _ in 0..20 {
        b.tick_shock_stun(0, &mut health_events);
        if b.motion.collision.landing_bounce.events > 0 {
            break;
        }
    }
    assert!(
        b.motion.collision.landing_bounce.events > 0,
        "landing records bounce sound residual"
    );
    assert!(b.motion.collision.landing_bounce.fall_dy > 0.0);
    assert!(b.motion.collision.landing_bounce.volume >= 0.25 && b.motion.collision.landing_bounce.volume <= 1.0);
    // C++ doBounceSound no-ops unless BounceSound was authored.
    assert_eq!(b.motion.collision.landing_bounce.audio_pending, 0);
    assert!(b.take_bounce_audio_pending().is_none());
    b.set_bounce_sound(BOUNCE_SOUND_DEFAULT);
    b.record_bounce_land(2.0);
    assert!(b.motion.collision.landing_bounce.audio_pending > 0);
    let (name, vol) = b.take_bounce_audio_pending().expect("pending");
    assert_eq!(name, BOUNCE_SOUND_DEFAULT);
    assert!((vol - b.motion.collision.landing_bounce.volume).abs() < 1e-5);
    let v_small = bounce_sound_volume(0.05, 1.0);
    let v_big = bounce_sound_volume(0.25, 50.0);
    assert!(v_big >= v_small);

    // Immune falling takes no damage.
    let mut ti = ThingTemplate::new("ImmuneFall");
    ti.add_kind_of(KindOf::Vehicle);
    let mut i = Object::new(ti, ObjectId(44), Team::USA);
    i.active_body_ledger.health.current = 100.0;
    i.motion.collision.immune_to_falling_damage = true;
    assert_eq!(i.apply_shock_fall_damage(0, -30.0, &mut health_events), 0.0);
    assert_eq!(i.active_body_ledger.health.current, 100.0);
}

#[test]
fn physics_held_wreck_friction_stun_shock() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    use crate::game_logic::{
        KindOf, Object, ObjectId, Team, ThingTemplate, MIN_NON_AERO_FRICTION_RESIDUAL,
    };
    use glam::Vec3;

    // HELD/contained skips Euler.
    let mut th = ThingTemplate::new("HeldInf");
    th.add_kind_of(KindOf::Infantry);
    let mut held = Object::new(th, ObjectId(501), Team::USA);
    held.set_contained_by(Some(ObjectId(99)));
    held.set_position(Vec3::new(0.0, 2.0, 0.0));
    held.movement.velocity = Vec3::new(4.0, -1.0, 0.0);
    let _ = held.tick_physics_motion_step(0, 0.0, &mut health_events);
    assert!(
        (held.get_position().x).abs() < 1e-4,
        "HELD must not integrate pos+=vel; x={}",
        held.get_position().x
    );

    // Dead wrecks keep Euler (fall from mid-air).
    let mut tw = ThingTemplate::new("DeadTank");
    tw.add_kind_of(KindOf::Vehicle);
    let mut wreck = Object::new(tw, ObjectId(502), Team::USA);
    wreck.active_body_ledger.health.current = 0.0;
    wreck.status.effectively_dead = true;
    wreck.set_position(Vec3::new(0.0, 5.0, 0.0));
    wreck.set_velocity_per_tick(Vec3::new(0.0, -2.0, 0.0));
    wreck.motion.physics_motion.allow_to_fall = true;
    wreck.motion.collision.immune_to_falling_damage = true;
    let _ = wreck.tick_physics_motion_step(0, 0.0, &mut health_events);
    assert!(
        wreck.get_position().y < 5.0,
        "dead wreck must keep Euler; y={}",
        wreck.get_position().y
    );

    // 5cm hop still uses ground friction (not aero=0).
    let mut tf = ThingTemplate::new("Hopper");
    tf.add_kind_of(KindOf::Vehicle);
    let mut hop = Object::new(tf, ObjectId(503), Team::USA);
    hop.set_position(Vec3::new(0.0, 0.08, 0.0));
    hop.motion.surface.ground_height = 0.0;
    hop.status.airborne_target = true;
    hop.movement.velocity = Vec3::new(0.0, 0.0, 10.0);
    hop.motion.physics.physics_mass = 1.0;
    hop.motion.physics.lateral_friction = 0.15;
    hop.apply_frictional_forces(0);
    hop.apply_pending_velocity_change();
    assert!(
        hop.movement.velocity.z.abs() < 10.0,
        "5cm hop must scrub with ground friction, vz={}",
        hop.movement.velocity.z
    );

    // MIN_NON_AERO floor 0.01.
    hop.motion.physics.forward_friction = 0.0;
    hop.motion.physics_motion.extra_friction = -1.0;
    assert!((hop.get_forward_friction() - MIN_NON_AERO_FRICTION_RESIDUAL).abs() < 1e-6);
    assert!((hop.get_lateral_friction() - MIN_NON_AERO_FRICTION_RESIDUAL).abs() < 1e-6);
    // Stun relief at 3-frame height (9 with g=-1), not 5cm.
    let mut ts = ThingTemplate::new("Tossed");
    ts.add_kind_of(KindOf::Infantry);
    let mut stun = Object::new(ts, ObjectId(504), Team::USA);
    // C++ relief gate: |vel|<STUN_RELIEF_EPSILON (PhysicsUpdate.cpp:42,674-677)
    // OR !isSignificantlyAboveTerrain (Thing.cpp:308-311, height > 9*|gravity|;
    // retail GameData.ini Gravity=-64/900 per frame² → 0.64wu band).
    stun.motion.shock.stun_frames = 20;
    stun.set_position(Vec3::new(0.0, 4.0, 0.0));
    stun.motion.surface.ground_height = 0.0;
    stun.set_velocity_per_tick(Vec3::new(2.0, -1.0, 0.0));
    stun.tick_shock_stun(0, &mut health_events);
    assert_eq!(
        stun.motion.shock.stun_frames, 20,
        "height 4 (2.93 after tick) is significantly airborne: stun persists"
    );
    // Keep the landing state for one tick before control returns.
    stun.set_position(Vec3::new(0.0, 0.5, 0.0));
    stun.set_velocity_per_tick(Vec3::new(2.0, -1.0, 0.0));
    stun.tick_shock_stun(0, &mut health_events);
    assert!(stun.motion.shock.grounded_once && stun.is_shock_stunned());
    stun.movement.velocity = Vec3::ZERO;
    stun.tick_shock_stun(1, &mut health_events);
    assert!(!stun.is_shock_stunned(), "relief follows a settled contact");

    // Shock toss has no invented 80 cap.
    let mut tk = ThingTemplate::new("MoabVic");
    tk.add_kind_of(KindOf::Vehicle);
    let mut tossed = Object::new(tk, ObjectId(505), Team::USA);
    tossed.motion.physics.physics_mass = 1.0;
    tossed.motion.shock.resistance = 0.0;
    tossed.status.airborne_target = false;
    let applied = tossed.apply_shock_wave_impulse(Vec3::new(200.0, 20.0, 0.0));
    assert!(applied);
    tossed.integrate_physics_force_phase(0);
    assert!(
        tossed.velocity_per_tick().length() > 80.0,
        "shock must not cap |v| at 80; |v|={}",
        tossed.velocity_per_tick().length()
    );

    // Non-stun landing records bounce + pending ground collide.
    let mut tl = ThingTemplate::new("Lander");
    tl.add_kind_of(KindOf::Vehicle);
    let mut land = Object::new(tl, ObjectId(506), Team::USA);
    land.set_position(Vec3::new(0.0, 3.0, 0.0));
    land.set_velocity_per_tick(Vec3::new(0.0, -4.0, 0.0));
    land.active_body_ledger.health.current = 10_000.0;
    land.motion.physics_motion.was_airborne_last_frame = true;
    land.motion.collision.immune_to_falling_damage = false;
    let _ = land.tick_physics_motion_step(0, 0.0, &mut health_events);
    assert!(land.motion.collision.landing_bounce.events > 0);
    assert_eq!(land.motion.collision.landing_bounce.audio_pending, 0);
    assert!(land.motion.physics_motion.pending_ground_collide);
}

#[test]
fn tick_physics_motion_step_destroys_nan_position() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    use glam::Vec3;
    let mut tmpl = ThingTemplate::new("NanWreck");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(tmpl, ObjectId(9201), Team::USA);
    o.set_position(Vec3::new(3.0, 4.0, 5.0));
    o.motion.surface.ground_height = 0.0;
    o.motion.physics_motion.allow_to_fall = true;
    o.movement.target_position = None;
    o.movement.path.clear();
    o.movement.velocity = Vec3::new(f32::NAN, 0.0, 0.0);
    let _ = o.tick_physics_motion_step(0, 0.0, &mut health_events);
    assert!(o.status.destroyed, "NaN translation must destroyObject");
    let p = o.get_position();
    assert!(
        p.x.is_finite() && p.y.is_finite() && p.z.is_finite(),
        "must not write NaN pose; pos={p:?}"
    );
}

#[test]
fn airborne_target_uses_airborne_targeting_height_not_5cm() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let mut tmpl = ThingTemplate::new("TossedTank");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut tank = Object::new(tmpl, ObjectId(9101), Team::USA);
    tank.set_position(Vec3::new(0.0, 10.0, 0.0));
    tank.motion.surface.ground_height = 0.0;
    tank.status.airborne_target = true;
    tank.motion.locomotor.loco_appearance = LocomotorAppearance::Hover;
    tank.stamp_airborne_target_from_locomotor();
    assert!(
        !tank.status.airborne_target,
        "default INT_MAX must not flag tossed tanks as AA victims"
    );

    tank.set_position(Vec3::new(0.0, 1.0, 0.0));
    tank.movement.target_position = Some(Vec3::new(10.0, 1.0, 0.0));
    tank.movement.velocity = Vec3::ZERO;
    tank.motion.physics_motion.was_airborne_last_frame = false;
    let _ = tank.tick_physics_motion_step(0, 0.0, &mut health_events);
    assert!(
        !tank.status.airborne_target,
        "physics 5cm airborne must not set AIRBORNE_TARGET"
    );
    assert!(
        tank.motion.physics_motion.was_airborne_last_frame,
        "1m above terrain is still physically airborne"
    );

    let mut air_t = ThingTemplate::new("AirLocoProbe");
    air_t.add_kind_of(KindOf::Aircraft);
    let mut air = Object::new(air_t, ObjectId(9102), Team::USA);
    air.sensors.vision.airborne_targeting_height = 30;
    air.motion.surface.ground_height = 0.0;
    air.set_position(Vec3::new(0.0, 30.0, 0.0));
    air.stamp_airborne_target_from_locomotor();
    assert!(
        !air.status.airborne_target,
        "C++ AIUpdate uses strictly greater than AirborneTargetingHeight"
    );
    air.set_position(Vec3::new(0.0, 31.0, 0.0));
    air.stamp_airborne_target_from_locomotor();
    assert!(air.status.airborne_target);
}

#[test]
fn airborne_target_prefers_current_locomotor_template_over_detached_cache() {
    let mut binding =
        crate::game_logic::locomotor_bootstrap::fixture_locomotor_binding("BasicHumanLocomotor")
            .expect("fixture locomotor");
    std::sync::Arc::make_mut(&mut binding).airborne_targeting_height = 0;

    let mut tmpl = ThingTemplate::new("SelectedLocomotorThreshold");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut object = Object::new(tmpl, ObjectId(9103), Team::USA);
    object.motion.locomotor.selected_locomotor_definition = Some(binding);
    // A stale serialized/host scalar must not override the selected template:
    // C++ AIUpdate.cpp:2276-2279 dereferences m_curLocomotor and Locomotor.h:255
    // reads that locomotor's template.
    object.sensors.vision.airborne_targeting_height = i32::MAX;
    object.motion.surface.ground_height = 0.0;
    object.set_position(Vec3::new(0.0, 1.0, 0.0));
    object.stamp_airborne_target_from_locomotor();
    assert!(object.status.airborne_target);
}

#[test]
fn stunned_off_map_cliff_water_kills_without_loco() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    use crate::game_logic::host_deliver_payload::{
        is_off_map_default, RESIDUAL_MAP_EXTENT_MAX_X,
    };
    let mut tmpl = ThingTemplate::new("GroundTank");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(tmpl, ObjectId(31), Team::USA);
    o.motion.shock.stun_frames = 30;
    o.ensure_locomotor_surfaces();
    assert!(o.has_locomotor_for_surface(LOCO_SURFACE_GROUND));
    assert!(!o.has_locomotor_for_surface(LOCO_SURFACE_CLIFF));
    assert!(!o.has_locomotor_for_surface(LOCO_SURFACE_WATER));
    o.set_position(glam::Vec3::new(RESIDUAL_MAP_EXTENT_MAX_X + 50.0, 0.0, 0.0));
    assert!(is_off_map_default(o.get_position()));
    assert!(o.test_stunned_unit_for_destruction(
        0,
        &mut health_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
    ));
    assert!(o.status.destroyed);
    assert_eq!(
        o.status.death.kind,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal
    );
    assert!(o.active_body_ledger.health.current <= 0.0);

    let mut t2 = ThingTemplate::new("CliffVictim");
    t2.add_kind_of(KindOf::Infantry);
    let mut c = Object::new(t2, ObjectId(32), Team::USA);
    c.motion.shock.stun_frames = 20;
    c.motion.surface.cell_is_cliff = true;
    c.set_position(glam::Vec3::ZERO);
    assert!(c.test_stunned_unit_for_destruction(
        0,
        &mut health_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
    ));
    assert!(c.status.destroyed);

    let mut t3 = ThingTemplate::new("WaterVictim");
    t3.add_kind_of(KindOf::Vehicle);
    let mut w = Object::new(t3, ObjectId(33), Team::USA);
    w.motion.shock.stun_frames = 20;
    w.motion.surface.cell_is_underwater = true;
    w.set_position(glam::Vec3::ZERO);
    assert!(w.test_stunned_unit_for_destruction(
        0,
        &mut health_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
    ));
    assert!(w.status.destroyed);

    let mut th = ThingTemplate::new("AmphibHover");
    th.add_kind_of(KindOf::Vehicle);
    let mut h = Object::new(th, ObjectId(34), Team::USA);
    h.motion.shock.stun_frames = 20;
    h.motion.locomotor.locomotor_surfaces = LOCO_SURFACE_GROUND | LOCO_SURFACE_WATER;
    h.motion.surface.cell_is_underwater = true;
    h.set_position(glam::Vec3::ZERO);
    assert!(!h.test_stunned_unit_for_destruction(
        0,
        &mut health_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
    ));
    assert!(!h.status.destroyed);
    h.motion.surface.cell_is_underwater = false;
    h.motion.surface.cell_is_cliff = true;
    h.motion.locomotor.locomotor_surfaces |= LOCO_SURFACE_CLIFF;
    assert!(!h.test_stunned_unit_for_destruction(
        0,
        &mut health_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
    ));
}

#[test]
fn stunned_ai_less_debris_keeps_tumbling_on_cliff_water() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    use crate::game_logic::host_deliver_payload::RESIDUAL_MAP_EXTENT_MAX_X;

    let mut debris_t = ThingTemplate::new("GenericDebris");
    let mut debris = Object::new(debris_t, ObjectId(351), Team::Neutral);
    debris.motion.shock.stun_frames = 20;
    debris.motion.surface.cell_is_cliff = true;
    debris.set_position(glam::Vec3::ZERO);
    assert!(!debris.has_ai_update_interface());
    assert!(!debris.test_stunned_unit_for_destruction(
        0,
        &mut health_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
    ));
    assert!(!debris.status.destroyed);

    debris.motion.surface.cell_is_cliff = false;
    debris.motion.surface.cell_is_underwater = true;
    assert!(!debris.test_stunned_unit_for_destruction(
        0,
        &mut health_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
    ));
    assert!(!debris.status.destroyed);

    let mut crate_t = ThingTemplate::new("SalvageCrate");
    crate_t.add_kind_of(KindOf::Crate);
    let mut crate_obj = Object::new(crate_t, ObjectId(352), Team::Neutral);
    crate_obj.motion.shock.stun_frames = 20;
    crate_obj.motion.surface.cell_is_cliff = true;
    crate_obj.motion.surface.cell_is_underwater = true;
    crate_obj.set_position(glam::Vec3::ZERO);
    assert!(!crate_obj.has_ai_update_interface());
    assert!(!crate_obj.test_stunned_unit_for_destruction(
        0,
        &mut health_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
    ));
    assert!(!crate_obj.status.destroyed);

    // C++ still kills AI-less stunned debris when upside-down or off-map.
    debris.motion.surface.cell_is_underwater = false;
    debris.apply_physics_ypr(0.0, 0.0, std::f32::consts::PI);
    assert!(debris.test_stunned_unit_for_destruction(
        0,
        &mut health_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
    ));
    assert!(debris.status.destroyed);

    let mut off = Object::new(
        ThingTemplate::new("GenericDebris"),
        ObjectId(353),
        Team::Neutral,
    );
    off.motion.shock.stun_frames = 20;
    off.set_position(glam::Vec3::new(RESIDUAL_MAP_EXTENT_MAX_X + 50.0, 0.0, 0.0));
    assert!(off.test_stunned_unit_for_destruction(
        0,
        &mut health_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
    ));
    assert!(off.status.destroyed);
}

#[test]
fn stunned_center_of_mass_offset_scales_pitch() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let mut tmpl = ThingTemplate::new("ComTruck");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(tmpl, ObjectId(35), Team::USA);
    o.motion.physics.center_of_mass_offset = 2.0;
    o.motion.physics.pitch_roll_yaw_factor = 1.0;
    o.motion.shock.stun_frames = 20;
    o.motion.shock.pitch_rate = 0.2;
    o.motion.shock.yaw_rate = 0.0;
    o.motion.shock.roll_rate = 0.0;
    o.set_position(glam::Vec3::new(0.0, 2.0, 0.0));
    o.motion.surface.ground_height = 0.0;
    let mut raw = Object::new(ThingTemplate::new("ComRaw"), ObjectId(36), Team::USA);
    raw.motion.physics.center_of_mass_offset = 0.0;
    raw.motion.physics.pitch_roll_yaw_factor = 1.0;
    raw.motion.shock.stun_frames = 20;
    raw.motion.shock.pitch_rate = 0.2;
    raw.motion.shock.yaw_rate = 0.0;
    raw.motion.shock.roll_rate = 0.0;
    raw.set_position(glam::Vec3::new(0.0, 2.0, 0.0));
    raw.motion.surface.ground_height = 0.0;
    // Nose-up so remaining = π/2 - π/4 = π/4, sin < 1.
    o.apply_physics_ypr(0.0, std::f32::consts::FRAC_PI_4, 0.0);
    raw.apply_physics_ypr(0.0, std::f32::consts::FRAC_PI_4, 0.0);
    let pitch = |m: glam::Mat4| {
        let f = m.x_axis;
        f.y.atan2((f.x * f.x + f.z * f.z).sqrt())
    };
    let o0 = pitch(o.get_transform_matrix());
    let r0 = pitch(raw.get_transform_matrix());
    o.tick_shock_stun(0, &mut health_events);
    raw.tick_shock_stun(0, &mut health_events);
    let o_dpitch = (pitch(o.get_transform_matrix()) - o0).abs();
    let r_dpitch = (pitch(raw.get_transform_matrix()) - r0).abs();
    assert!(
        o_dpitch + 1e-5 < r_dpitch,
        "stunned COM offset must damp pitch vs raw rate ({o_dpitch} vs {r_dpitch})"
    );
}

#[test]
fn motion_step_bounce_rights_tilted_not_just_flipped() {
    let mut tmpl = ThingTemplate::new("TiltWreck");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(tmpl, ObjectId(24), Team::USA);
    o.set_position(glam::Vec3::new(0.0, 2.0, 0.0));
    o.apply_physics_ypr(0.0, std::f32::consts::FRAC_PI_4, 0.0);
    let up_before = o.physics_transform_up_y();
    assert!(
        up_before > 0.0 && up_before < 0.99,
        "tilted but not flipped: {up_before}"
    );
    o.motion.shock.allow_bounce = true;
    o.motion.physics_motion.original_allow_bounce = false;
    o.set_velocity_per_tick(glam::Vec3::new(0.0, -4.0, 0.0));
    o.motion.collision.immune_to_falling_damage = true;
    let force = o.compute_ground_bounce_force(2.0, -0.1, 0.0);
    assert!(force.is_some(), "vy<0 ground contact must bounce");
    assert!(
        o.physics_transform_up_y() > 0.99,
        "tilted wreck must right on bounce, up={}",
        o.physics_transform_up_y()
    );

    // Flip is preserved through handleBounce so stun-kill still sees up<0.
    let mut ftmpl = ThingTemplate::new("FlipKeep");
    ftmpl.add_kind_of(KindOf::Vehicle);
    let mut f = Object::new(ftmpl, ObjectId(25), Team::USA);
    f.set_position(glam::Vec3::new(0.0, 2.0, 0.0));
    f.apply_physics_ypr(0.0, 0.0, std::f32::consts::PI);
    assert!(f.physics_transform_up_y() < 0.0);
    f.motion.shock.allow_bounce = true;
    f.set_velocity_per_tick(glam::Vec3::new(0.0, -4.0, 0.0));
    assert!(f.compute_ground_bounce_force(2.0, -0.1, 0.0).is_some());
    assert!(
        f.physics_transform_up_y() < 0.0,
        "flipped pose must survive first-righting for stun kill"
    );
}

#[test]
fn motion_step_bounce_keeps_inverted_roll_for_stun_kill() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // Leftover handle_bounce 0-or-PI must survive the live Euler.
    // Inverted stunned wrecks die; inverted non-stunned poses stay flipped.
    let mut st = ThingTemplate::new("StunFlipStep");
    st.add_kind_of(KindOf::Vehicle);
    st.body.max_health = 100.0;
    let mut stunned = Object::new(st, ObjectId(26), Team::USA);
    stunned.active_body_ledger.health.current = 100.0;
    stunned.set_position(glam::Vec3::new(0.0, 2.0, 0.0));
    stunned.apply_physics_ypr(0.0, 0.0, std::f32::consts::PI);
    assert!(stunned.physics_transform_up_y() < 0.0);
    stunned.motion.shock.allow_bounce = true;
    stunned.motion.shock.stun_frames = 40;
    stunned.set_velocity_per_tick(glam::Vec3::new(0.0, -4.0, 0.0));
    stunned.motion.collision.immune_to_falling_damage = true;
    let _ = stunned.tick_physics_motion_step(0, 0.0, &mut health_events);
    assert!(
        stunned.status.destroyed,
        "hq-p6amn: inverted stunned must die on motion-step bounce"
    );

    let mut wt = ThingTemplate::new("WreckFlipStep");
    wt.add_kind_of(KindOf::Vehicle);
    let mut wreck = Object::new(wt, ObjectId(27), Team::USA);
    wreck.set_position(glam::Vec3::new(0.0, 2.0, 0.0));
    wreck.apply_physics_ypr(0.0, 0.0, std::f32::consts::PI);
    wreck.motion.shock.allow_bounce = true;
    wreck.set_velocity_per_tick(glam::Vec3::new(0.0, -4.0, 0.0));
    wreck.motion.collision.immune_to_falling_damage = true;
    wreck.motion.collision.kill_when_resting_on_ground = false;
    let bounced = wreck.tick_physics_motion_step(0, 0.0, &mut health_events);
    assert!(bounced, "hq-p6amn: inverted wreck must bounce");
    assert!(
        wreck.physics_transform_up_y() < 0.0,
        "hq-p6amn: inverted wreck pose must survive motion-step, up={}",
        wreck.physics_transform_up_y()
    );
    assert!(!wreck.status.destroyed);
}

#[test]
fn shock_bounce_keep_flip_before_stun_test() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    // handle_shock_ground_bounce must 0-or-PI right before
    // testStunned so a flip discretized from up-Y still kills.
    let mut tmpl = ThingTemplate::new("ShockFlip");
    tmpl.add_kind_of(KindOf::Vehicle);
    tmpl.body.max_health = 100.0;
    let mut o = Object::new(tmpl, ObjectId(28), Team::USA);
    o.active_body_ledger.health.current = 100.0;
    o.set_position(glam::Vec3::new(0.0, 2.0, 0.0));
    o.apply_physics_ypr(0.0, 0.0, std::f32::consts::PI);
    assert!(o.physics_transform_up_y() < 0.0);
    o.motion.shock.allow_bounce = true;
    o.motion.shock.stun_frames = 40;
    o.set_velocity_per_tick(glam::Vec3::new(0.0, -4.0, 0.0));
    let bounced = o.handle_shock_ground_bounce(
        0,
        2.0,
        -0.1,
        0.0,
        &mut health_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    assert!(
        o.status.destroyed,
        "inverted stunned must die after keep_flip"
    );
    assert_eq!(bounced, 0.0);

    let mut wtmpl = ThingTemplate::new("ShockWreckFlip");
    wtmpl.add_kind_of(KindOf::Vehicle);
    let mut w = Object::new(wtmpl, ObjectId(29), Team::USA);
    w.set_position(glam::Vec3::new(0.0, 2.0, 0.0));
    w.apply_physics_ypr(0.0, 0.0, std::f32::consts::PI);
    w.motion.shock.allow_bounce = true;
    w.set_velocity_per_tick(glam::Vec3::new(0.0, -4.0, 0.0));
    assert!(
        w.handle_shock_ground_bounce(
            0,
            2.0,
            -0.1,
            0.0,
            &mut health_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
        ) > 0.0
    );
    assert!(
        w.physics_transform_up_y() < 0.0,
        "hq-p6amn: shock bounce must keep inverted roll, up={}",
        w.physics_transform_up_y()
    );
}

#[test]
fn stunned_upside_down_bounce_kills_and_freefall_disables() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let mut tmpl = ThingTemplate::new("StunKill");
    tmpl.add_kind_of(KindOf::Vehicle);
    tmpl.body.max_health = 100.0;
    let mut o = Object::new(tmpl, ObjectId(21), Team::USA);
    o.active_body_ledger.health.current = 100.0;
    assert!(o.apply_shock_wave_impulse(glam::Vec3::new(5.0, 30.0, 0.0)));
    o.motion.shock.allow_bounce = true;
    o.motion.shock.stun_frames = 40;
    // Simulate bounce path with downward impact from above ground.
    o.set_position(glam::Vec3::new(0.0, 2.0, 0.0));
    // Invert integrated pose (C++ Get_Z_Vector().Z < 0) after set_position.
    o.apply_physics_ypr(0.0, 0.0, std::f32::consts::PI);
    o.set_velocity_per_tick(glam::Vec3::new(0.0, -4.0, 0.0));
    let bounced = o.handle_shock_ground_bounce(
        0,
        2.0,
        -0.1,
        0.0,
        &mut health_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    assert!(o.status.destroyed, "upside-down stunned must die on bounce");
    assert_eq!(bounced, 0.0);
    // Freefall disable residual while airborne.
    let mut t2 = ThingTemplate::new("FreeFallDis");
    t2.add_kind_of(KindOf::Vehicle);
    let mut a = Object::new(t2, ObjectId(22), Team::USA);
    assert!(a.apply_shock_wave_impulse(glam::Vec3::new(0.0, 50.0, 0.0)));
    a.set_position(glam::Vec3::ZERO);
    // Climb a few frames.
    for _ in 0..5 {
        if a.get_position().y > 0.2 {
            break;
        }
        a.tick_shock_stun(0, &mut health_events);
    }
    if a.get_position().y > 0.05 {
        assert!(a.status.disabled.freefall || a.is_disabled());
        assert!(a.is_freefall_disabled() || a.is_disabled());
    }
    // Land fully.
    for _ in 0..80 {
        a.tick_shock_stun(0, &mut health_events);
        if a.motion.shock.stun_frames == 0 && a.get_position().y <= 0.01 {
            break;
        }
    }
    if a.get_position().y <= 0.01 && !a.status.destroyed {
        assert!(
            !a.status.disabled.freefall,
            "grounded clears DISABLED_FREEFALL"
        );
    }
}
