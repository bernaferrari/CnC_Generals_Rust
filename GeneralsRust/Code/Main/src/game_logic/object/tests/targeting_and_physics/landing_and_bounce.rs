use super::*;

fn motion_probe() -> Object {
    let mut template = ThingTemplate::new("MotionProbe");
    template.set_health(100.).add_kind_of(KindOf::Vehicle);
    let mut body = Object::new(template, ObjectId(7007), Team::USA);
    body.set_position(glam::Vec3::new(100., 10., 100.));
    body
}

#[test]
fn coast_and_shock_use_the_same_clock_after_a_march() {
    use glam::Vec3;
    let mut body = motion_probe();
    let start = body.get_position();
    body.motion.locomotor.horizontal_stepped_frame = Some(8);
    body.movement.velocity = Vec3::new(60., 30., -30.);
    assert_eq!(body.motion_destination(8), start + Vec3::Y);
    assert_eq!(body.motion_destination(9), start + Vec3::new(2., 1., -1.));

    // A shock interrupts the old command without losing the sideways hit.
    body.movement.target_position = Some(start + Vec3::X * 80.);
    body.motion.locomotor.is_braking = true;
    body.motion.shock.resistance = 0.;
    body.motion.physics.physics_mass = 2.;
    assert!(body.apply_shock_wave_impulse(Vec3::new(0., 2., 4.)));
    body.apply_pending_velocity_change();
    assert_eq!(body.motion_destination(8), start + Vec3::Y * 2.);
    assert_eq!(body.motion_destination(9), start + Vec3::new(2., 2., 1.));
    assert_eq!(body.physical_velocity(), Vec3::new(60., 60., 30.));

    let mut thrust = motion_probe();
    thrust.motion.locomotor.loco_appearance = LocomotorAppearance::Thrust;
    body.transfer_velocity_to(&mut thrust);
    assert_eq!(thrust.motion_destination(9), body.motion_destination(9));
}

#[test]
fn wake_and_tracks_sample_the_same_speed_during_a_shock() {
    use generals_sim::surface_motion::Coupling;
    use glam::Vec3;
    let mut body = motion_probe();
    body.set_position(Vec3::ZERO);
    body.motion.shock.stun_frames = 4;
    body.movement.velocity = Vec3::Z * 15.;
    let (kind, velocity) = body.moving_contact().unwrap();
    assert_eq!(kind, Coupling::Hull);
    assert_eq!(velocity, Vec3::Z * 15.);
    body.motion.locomotor.horizontal_stepped_frame = Some(3);
    assert_eq!(body.moving_contact(), Some((kind, velocity)));
    body.movement.velocity = Vec3::Z * 0.5;
    assert!(body.moving_contact().is_none());
}

#[test]
fn fall_damage_is_independent_of_heading_and_motion_controller() {
    use glam::Vec3;
    let damage = |velocity: Vec3, marched: bool, thrust: bool| {
        let mut body = motion_probe();
        if thrust {
            body.motion.locomotor.loco_appearance = LocomotorAppearance::Thrust;
        }
        body.motion.locomotor.horizontal_stepped_frame = marched.then_some(1);
        body.movement.velocity = velocity;
        body.apply_shock_fall_damage(2, velocity.y, &mut Default::default())
    };
    let hard = damage(Vec3::new(30., -180., 0.), false, false);
    assert!(hard > 0.);
    assert_eq!(damage(Vec3::new(30., -180., 0.), true, false), hard);
    assert_eq!(damage(Vec3::new(30., -180., 0.), false, true), hard);
    assert_eq!(damage(Vec3::new(0., -45., 0.), false, true), 0.);
    // The same 2.5 units of slip, first cardinal and then diagonal.
    assert_eq!(damage(Vec3::new(75., -180., 0.), false, false), 0.);
    assert_eq!(damage(Vec3::new(45., -180., 60.), false, false), 0.);
}

#[test]
fn landing_cancels_descent_even_when_ground_is_crossed_mid_tick() {
    use glam::Vec3;
    for thrust in [false, true] {
        for height in [0.25, 1.25] {
            let mut body = motion_probe();
            body.set_position(Vec3::new(100., height, 100.));
            body.motion.physics_motion.was_airborne_last_frame = true;
            body.motion.shock.allow_bounce = false;
            if thrust {
                body.motion.locomotor.loco_appearance = LocomotorAppearance::Thrust;
            }
            body.movement.velocity.y = -45.;
            assert!(!body.tick_physics_motion_step(2, 0., &mut Default::default()));
            assert_eq!(body.get_position().y, 0.);
            assert_eq!(body.movement.velocity.y, 0.);
            assert_eq!(body.active_body_ledger.health.current, 100.);
        }
    }
}

#[test]
fn thrust_hands_all_axes_to_a_falling_wreck_once() {
    use glam::Vec3;
    let mut body = motion_probe();
    body.motion.locomotor.loco_appearance = LocomotorAppearance::Thrust;
    body.active_body_ledger.health.current = 0.;
    body.movement.velocity = Vec3::new(60., -30., 15.);
    body.motion.physics.pending_velocity_change = Vec3::new(0., 0., 30.);
    let before = body.motion_destination(2);
    assert!(body.begin_slow_death_from_ini(
        2,
        &Default::default(),
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    ));
    assert_eq!(body.motion_destination(3), before);
    assert_eq!(body.movement.velocity, Vec3::new(60., -30., 15.));
    assert_eq!(body.physical_velocity(), Vec3::new(60., -30., 15.));
    body.apply_pending_velocity_change();
    assert_eq!(body.motion_destination(4), before + Vec3::Z);
}

#[test]
fn combined_blast_keeps_wreck_momentum_and_only_uncancelled_sideways_pressure() {
    use crate::game_logic::object::blast::BlastLoad;
    use glam::Vec3;
    let launch = |opposing: f32| {
        let mut body = motion_probe();
        body.active_body_ledger.health.current = 0.;
        body.movement.velocity = Vec3::Z * 15.;
        assert!(body.begin_slow_death_from_ini(
            2, &Default::default(),
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        ));
        body.set_loose(Vec3::ONE).push(Vec3::Z * 4., Vec3::ZERO);
        // The rigid body has already received a hit this tick. Its mirror
        // still holds the old launch speed until the next integration.
        assert_eq!(body.physical_velocity().z, 19.);
        let mut load = BlastLoad::default();
        load.add(Vec3::X, 4. - opposing, 100.);
        load.add(-Vec3::X, opposing, 100.);
        load.resolve(&mut body);
        body.physical_velocity()
    };
    let (full, half, cancelled) = (launch(0.), launch(1.), launch(2.));
    assert!(full.x > 0. && full.y > 0.);
    assert!((half.x - 0.5 * full.x).abs() < 0.001);
    assert_eq!(cancelled.x, 0.);
    for v in [full, half, cancelled] {
        assert_eq!(v.z, 19.);
        assert_eq!(v.y, full.y);
    }
}

#[test]
fn shock_fall_damage_splats_on_hard_landing() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    use crate::game_logic::combat::DamageType;
    use crate::game_logic::host_enum_table_residual::{host_model_condition_has, MC_BIT_SPLATTED};
    use crate::game_logic::host_usa_pilot::HostDeathType;
    // leftover height_to_speed(40) with retail |g|=64/900 → ~2.385, not sqrt(80).
    let leftover_min = Object::min_fall_speed_for_damage();
    assert!((leftover_min - Object::fall_speed_per_tick_from_height(40.0)).abs() < 1e-3);
    assert!(leftover_min > 2.0 && leftover_min < 3.0);
    assert!((leftover_min - (80.0f32).sqrt()).abs() > 1.0);
    let mut tmpl = ThingTemplate::new("SplatVic");
    tmpl.add_kind_of(KindOf::Vehicle);
    tmpl.body.max_health = 50.0;
    let mut o = Object::new(tmpl, ObjectId(11), Team::USA);
    o.active_body_ledger.health.current = 50.0;
    o.active_body_ledger.health.maximum = 50.0;
    o.set_position(glam::Vec3::new(0.0, 5.0, 0.0));
    o.motion.shock.was_airborne = true;
    o.motion.shock.allow_bounce = false;
    o.motion.shock.stun_frames = 20;
    // Hard downward impact (steep fall, no lateral).
    o.movement.velocity = glam::Vec3::new(0.0, -600.0, 0.0);
    let dmg = o.apply_shock_fall_damage(0, -600.0, &mut health_events);
    assert!(dmg > 0.0, "expected fall damage, got {dmg}");
    // net = 20 - leftover ~2.385 ≈ 17.6 → wounds 50hp unit with mass1 factor1
    assert!(o.active_body_ledger.health.current < 50.0);
    // Stronger impact to splat.
    o.active_body_ledger.health.current = 5.0;
    o.status.destroyed = false;
    let dmg2 = o.apply_shock_fall_damage(0, -900.0, &mut health_events);
    assert!(dmg2 > 5.0);
    assert!(o.status.destroyed || o.active_body_ledger.health.current <= 0.0);
    if o.status.destroyed {
        assert_eq!(o.status.death_type, HostDeathType::Splatted);
        assert!(host_model_condition_has(
            o.model_condition_bits,
            MC_BIT_SPLATTED
        ));
    }
    // Shallow slope: large lateral vs vertical → no damage.
    let mut s = Object::new(
        {
            let mut t = ThingTemplate::new("SlopeVic");
            t.add_kind_of(KindOf::Vehicle);
            t
        },
        ObjectId(12),
        Team::USA,
    );
    s.active_body_ledger.health.current = 100.0;
    s.movement.velocity = glam::Vec3::new(1500.0, -150.0, 0.0);
    let d0 = s.apply_shock_fall_damage(0, -150.0, &mut health_events);
    assert_eq!(d0, 0.0, "below min fall speed");
    // Above min speed but shallow angle.
    let d1 = s.apply_shock_fall_damage(0, -600.0, &mut health_events);
    // |20/50|=0.4 < 3 → not steep
    assert_eq!(d1, 0.0, "shallow fall must not damage");
    let _ = DamageType::Falling;
}

#[test]
fn shock_bounce_settles_freefall_and_switches_to_stunned() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    use crate::game_logic::host_enum_table_residual::{
        host_model_condition_has, MC_BIT_FREEFALL, MC_BIT_STUNNED, MC_BIT_STUNNED_FLAILING,
    };
    let mut tmpl = ThingTemplate::new("BounceVic");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(tmpl, ObjectId(9), Team::USA);
    o.set_position(glam::Vec3::new(0.0, 0.0, 0.0));
    // Short, near-vertical toss. A tall 40vy arc carries the hull far outside
    // the default map extent / upside-down by the first bounce, so C++
    // testStunnedUnitForDestruction (PhysicsUpdate.cpp:505-517) kills it before
    // the grounded STUNNED flip can be observed. Keep the arc low and lateral
    // drift tiny so the first ground hit lands a living, stunned unit.
    assert!(o.apply_shock_wave_impulse(glam::Vec3::new(0.5, 6.0, 0.0)));
    assert!(o.motion.shock.allow_bounce);
    // Climb while velocity positive.
    let mut saw_air = false;
    let mut saw_bounce = false;
    let mut max_y = 0.0f32;
    let mut saw_stunned_after_ground = false;
    // One motion step followed by the status-only stun update.
    for i in 0..2000 {
        o.tick_shock_stun(i, &mut health_events);
        let y = o.get_position().y;
        max_y = max_y.max(y);
        if y > 0.5 {
            saw_air = true;
        }
        if o.motion.shock.grounded_once {
            saw_bounce = true;
            // While still stunned after first ground hit: STUNNED, not FLAILING.
            if o.motion.shock.stun_frames > 0 {
                assert!(
                    host_model_condition_has(o.model_condition_bits, MC_BIT_STUNNED),
                    "frames={} bits={:#x}",
                    o.motion.shock.stun_frames,
                    o.model_condition_bits
                );
                assert!(!host_model_condition_has(
                    o.model_condition_bits,
                    MC_BIT_STUNNED_FLAILING
                ));
                saw_stunned_after_ground = true;
            }
        }
        if o.motion.shock.stun_frames == 0 && o.get_position().y <= 0.01 {
            break;
        }
    }
    assert!(saw_air || max_y > 0.0, "shock lift should leave ground");
    assert!(saw_bounce || o.motion.shock.grounded_once, "must hit ground");
    assert!(
        saw_stunned_after_ground,
        "must observe STUNNED bit after ground while stun active"
    );
    // Settled: no freefall bit when grounded.
    if o.get_position().y <= 0.01 && o.movement.velocity.y.abs() < 0.5 {
        assert!(!host_model_condition_has(
            o.model_condition_bits,
            MC_BIT_FREEFALL
        ));
    }
    assert!(o.get_position().y >= -0.01, "must not sink below ground");
}

#[test]
fn shock_applies_random_rotation_and_optional_freefall_bit() {
    use crate::game_logic::host_enum_table_residual::{host_model_condition_has, MC_BIT_FREEFALL};
    // Integer draws -1/0/+1 come from the shared stream; fix them to +1
    // so the tumble witnesses are deterministic.
    let stream = game_engine::common::random_value::SessionRandom::default();
    stream.fix_int(-1, 1, 1);
    game_engine::common::random_value::with_session_random(&stream, || {
        let mut tmpl = ThingTemplate::new("RotVic");
        tmpl.add_kind_of(KindOf::Vehicle);
        let mut o = Object::new(tmpl, ObjectId(7), Team::USA);
        o.apply_physics_ypr(0.3, 0.2, -0.1);
        let initial = o.get_transform_matrix();
        assert!(o.apply_shock_wave_impulse(glam::Vec3::new(30.0, 20.0, 10.0)));
        assert!(o.motion.shock.yaw_rate.abs() > 1e-6);
        assert_eq!(o.get_transform_matrix(), initial, "impact only arms rates");
        let mut health_events = crate::game_logic::HostHealthEvents::default();
        o.tick_shock_stun(0, &mut health_events);
        assert_ne!(o.get_transform_matrix().x_axis, initial.x_axis);
        // C++ never sets MODELCONDITION_FREEFALL from shock: IS_IN_FREEFALL is only
        // raised through PhysicsBehavior::setIsInFreeFall by non-shock systems
        // (PhysicsUpdate.h:164), so even a strong upward toss must not show it.
        assert!(
            !host_model_condition_has(o.model_condition_bits, MC_BIT_FREEFALL),
            "shock never authors FREEFALL (PhysicsUpdate.cpp:774-778 reads a flag shock never sets)"
        );
        // C++ applyRandomRotation: only STICK_TO_GROUND skips tumble.
        let mut st = ThingTemplate::new("RotStruct");
        st.add_kind_of(KindOf::Structure);
        let mut s = Object::new(st, ObjectId(8), Team::USA);
        let s0 = s.get_orientation();
        s.apply_shock_random_rotation();
        let struct_tumbled = (s.get_orientation() - s0).abs() > 1e-6
            || s.motion.shock.yaw_rate.abs() > 1e-6
            || s.motion.shock.pitch_rate.abs() > 1e-6;
        assert!(struct_tumbled, "structure without stick must tumble");
        assert!(
            !s.apply_shock_wave_impulse(glam::Vec3::new(4.0, 8.0, 0.0)),
            "anchored structures cannot consume a toss"
        );
        assert_eq!(s.motion.physics.pending_velocity_change, glam::Vec3::ZERO);
        assert!(!s.is_shock_stunned());
        s.motion.physics_motion.allow_to_fall = true;
        assert!(s.apply_shock_wave_impulse(glam::Vec3::new(4.0, 8.0, 0.0)));

        let mut it = ThingTemplate::new("RotInf");
        it.add_kind_of(KindOf::Infantry);
        let mut inf = Object::new(it, ObjectId(81), Team::USA);
        inf.motion.physics_motion.stick_to_ground = false;
        let i0 = inf.get_orientation();
        inf.apply_shock_random_rotation();
        let inf_tumbled = (inf.get_orientation() - i0).abs() > 1e-6
            || inf.motion.shock.yaw_rate.abs() > 1e-6
            || inf.motion.shock.pitch_rate.abs() > 1e-6;
        assert!(inf_tumbled, "infantry without stick must tumble");

        let mut stuck_t = ThingTemplate::new("RotStuck");
        stuck_t.add_kind_of(KindOf::Infantry);
        let mut stuck = Object::new(stuck_t, ObjectId(82), Team::USA);
        stuck.motion.physics_motion.stick_to_ground = true;
        let st0 = stuck.get_orientation();
        stuck.apply_shock_random_rotation();
        assert!((stuck.get_orientation() - st0).abs() < 1e-6);
        assert_eq!(stuck.motion.shock.yaw_rate, 0.0);
    });
}

#[test]
fn handle_shock_ground_bounce_restores_original_allow_bounce() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let mut tmpl = ThingTemplate::new("StunBounceAllow");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(tmpl, ObjectId(91), Team::USA);
    o.motion.shock.allow_bounce = true;
    o.motion.physics_motion.original_allow_bounce = true;
    o.movement.velocity = glam::Vec3::ZERO;
    let bounced = o.handle_shock_ground_bounce(
        0,
        0.0,
        -0.1,
        0.0,
        &mut health_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    assert_eq!(bounced, 0.0);
    assert!(
        o.motion.shock.allow_bounce,
        "zero-force stun bounce must restore authored AllowBouncing"
    );

    let mut authored_off = Object::new(
        {
            let mut t = ThingTemplate::new("StunBounceOff");
            t.add_kind_of(KindOf::Vehicle);
            t
        },
        ObjectId(92),
        Team::USA,
    );
    authored_off.motion.shock.allow_bounce = true;
    authored_off.motion.physics_motion.original_allow_bounce = false;
    authored_off.movement.velocity = glam::Vec3::ZERO;
    let bounced_off = authored_off.handle_shock_ground_bounce(
        0,
        0.0,
        -0.1,
        0.0,
        &mut health_events,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    assert_eq!(bounced_off, 0.0);
    assert!(
        !authored_off.motion.shock.allow_bounce,
        "zero-force stun bounce must restore authored AllowBouncing=No"
    );
}

#[test]
fn bounce_damps_pitch_roll_rates_not_zero() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let mut tmpl = ThingTemplate::new("BounceDamp");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(tmpl, ObjectId(93), Team::USA);
    o.set_position(glam::Vec3::new(0.0, 2.0, 0.0));
    o.motion.shock.allow_bounce = true;
    o.motion.shock.yaw_rate = 1.0;
    o.motion.shock.pitch_rate = 1.0;
    o.motion.shock.roll_rate = 1.0;
    o.set_velocity_per_tick(glam::Vec3::new(0.0, -4.0, 0.0));
    o.motion.collision.immune_to_falling_damage = true;
    assert!(o.compute_ground_bounce_force(2.0, -0.1, 0.0).is_some());
    assert!((o.motion.shock.yaw_rate - 0.7).abs() < 1e-5);
    assert!((o.motion.shock.pitch_rate - 0.7).abs() < 1e-5);
    assert!((o.motion.shock.roll_rate - 0.7).abs() < 1e-5);

    let mut s = Object::new(
        {
            let mut t = ThingTemplate::new("StunDamp");
            t.add_kind_of(KindOf::Vehicle);
            t
        },
        ObjectId(94),
        Team::USA,
    );
    s.set_position(glam::Vec3::new(0.0, 2.0, 0.0));
    s.motion.shock.allow_bounce = true;
    s.motion.shock.yaw_rate = 1.0;
    s.motion.shock.pitch_rate = 1.0;
    s.motion.shock.roll_rate = 1.0;
    s.set_velocity_per_tick(glam::Vec3::new(0.0, -4.0, 0.0));
    s.motion.collision.immune_to_falling_damage = true;
    assert!(
        s.handle_shock_ground_bounce(
            0,
            2.0,
            -0.1,
            0.0,
            &mut health_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
        ) > 0.0
    );
    assert!((s.motion.shock.yaw_rate - 0.7).abs() < 1e-5);
    assert!((s.motion.shock.pitch_rate - 0.7).abs() < 1e-5);
    assert!((s.motion.shock.roll_rate - 0.7).abs() < 1e-5);
}

#[test]
fn shock_stun_blocks_attack_fire_and_flail_move() {
    let mut _attack_output = crate::game_logic::host_attack_log::AttackEvents::default();

    let mut tmpl = ThingTemplate::new("StunBlock");
    tmpl.add_kind_of(KindOf::Vehicle);
    let mut o = Object::new(tmpl, ObjectId(42), Team::USA);
    crate::fixture_content::arm_slot_with_stats(
        &mut o,
        0,
        Weapon {
            damage: 10.0,
            range: 100.0,
            reload_time: 0.0,
            last_fire_time: -100.0,
            can_target_ground: true,
            ..Weapon::default()
        },
    );
    assert!(o.can_attack());
    assert!(o.can_fire(0.0));
    assert!(o.can_move());
    assert!(o.apply_shock_wave_impulse(glam::Vec3::new(10.0, 5.0, 0.0)));
    assert!(o.is_shock_stunned());
    assert!(!o.can_attack(), "stunned cannot attack");
    assert!(!o.can_fire(0.0), "stunned cannot fire");
    // Flailing phase blocks commanded move.
    assert!(o.motion.shock.stun_frames > 15);
    assert!(!o.can_move(), "flailing cannot take move orders");
    // Settled stunned phase: move orders allowed (stagger), still no fire.
    o.motion.shock.stun_frames = 10;
    o.refresh_model_condition_bits();
    assert!(!o.can_attack());
    assert!(!o.can_fire(1.0));
    assert!(o.can_move(), "settled stun may stagger-move");
    // attack_target ignored while stunned.
    o.motion.shock.stun_frames = 20;
    o.attack_target(
        ObjectId(99),
        0,
        &mut _attack_output,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    assert!(o.targeting.target.is_none() || o.ai_state() != AIState::Attacking || !o.can_attack());
    // After stun clears, combat again.
    o.motion.shock.stun_frames = 0;
    o.refresh_model_condition_bits();
    assert!(o.can_attack());
    assert!(o.can_fire(2.0));
    assert!(o.can_move());
}
