use super::*;

#[test]
fn parsed_weapon_speed_controls_linear_dumb_projectile_samples() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let mut combat = CombatSystem::new();
    let _combat_serial = combat_test_guard();

    let parsed = parse_test_weapon_speed();
    let expected_speed_per_frame = cpp_weapon_speed_per_frame_for_test(300.0);
    let expected_speed_per_second = expected_speed_per_frame * 30.0_f32;
    assert_eq!(
        parsed.projectile_speed, expected_speed_per_frame,
            "300 units/sec parses through C++'s rounded 1/30f conversion"
    );

    let destination = Vec3::new(1_000.0, 0.0, 0.0);
    let mut pending = lifecycle_test_pending_projectile(
        parsed.effects.projectile_object.as_str(),
        None,
        destination,
    );
    pending.speed = parsed.projectile_speed;
    pending.speed_unit = ProjectileSpeedUnit::DistancePerLogicFrame;
    queue_projectile(&mut combat, pending);

    let mut objects = crate::game_logic::HostObjectStore::new();
    drain_pending_projectiles(
        &mut combat,
        objects.read(),
        0,
        &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
    );
    let projectile = combat
        .projectiles_snapshot()
        .into_iter()
        .next()
        .expect("parsed finite-speed shot materializes");
    assert_eq!(
        projectile.speed, expected_speed_per_second,
            "frame speed is converted back to runtime units/second"
    );

    // DumbProjectileBehavior.cpp:428 and BezFwdIterator.cpp:29–49:
    // ceil(length / speed) total samples, starting at the muzzle and
    // including the endpoint. This fixture authors a straight curve.
    let segments = (destination.x / expected_speed_per_frame).ceil() as usize;
    assert_eq!(projectile.flight_runtime.path_segments, segments);
    for expected_x in [0.0, destination.x / (segments - 1) as f32] {
        let _ = combat.update_projectiles(
            1.0 / 30.0,
            &mut objects,
            &mut health_events,
            &mut _ownership_output,
        );
        let projectile = combat
            .projectiles_snapshot()
            .pop()
            .expect("projectile remains in flight");
        assert!((projectile.position.x - expected_x).abs() < 1e-4);
    }
}

#[test]
fn parsed_weapon_speed_uses_frame_units_for_authored_dumb_path() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let mut combat = CombatSystem::new();
    let _combat_serial = combat_test_guard();

    crate::game_logic::weapon_bootstrap::ensure_host_weapon_store();
    let parsed = parse_test_weapon_speed();
    let expected_speed_per_frame = cpp_weapon_speed_per_frame_for_test(300.0);
    let expected_speed_per_second = expected_speed_per_frame * 30.0_f32;
    let start = Vec3::ZERO;
    let destination = Vec3::new(1_000.0, 0.0, 0.0);
    let projectile_name = "RangerFlashBangGrenade";
    let crate::game_logic::weapon_bootstrap::HostProjectileFlight::Dumb(authored) =
        crate::game_logic::weapon_bootstrap::host_projectile_flight_for_object_name(
            &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
            projectile_name,
        )
        .expect("retail grenade authors DumbProjectileBehavior")
    else {
        panic!("retail grenade must use DumbProjectileBehavior");
    };
    // C++ DumbProjectileBehavior.cpp:428 uses ceil(curve length /
    // m_flightPathSpeed), where Weapon.h:486 defines that speed in
    // distance per logic frame. Construct the curve directly here instead
    // of calling the Rust path builder under test.
    let to_cpp =
        |position: Vec3| glam::Vec3::new(position.x, position.z, position.y);
    let highest = 0.0; // Flat logical terrain admitted by the fixture below.
    let curve = gamelogic::weapon::bezier::BezierSegment::create_projectile_arc(
        to_cpp(start),
        to_cpp(destination),
        authored.first_height,
        authored.second_height,
        authored.first_percent_indent,
        authored.second_percent_indent,
        highest,
    );
    let expected_segments =
        (curve.get_approximate_length() / expected_speed_per_frame).ceil() as usize;

    let mut pending = lifecycle_test_pending_projectile(projectile_name, None, destination);
    pending.shooter_pos = start;
    pending.speed = parsed.projectile_speed;
    pending.speed_unit = ProjectileSpeedUnit::DistancePerLogicFrame;
    queue_projectile(&mut combat, pending);

    let mut objects = crate::game_logic::HostObjectStore::new();
    drain_pending_projectiles(
        &mut combat,
        objects.read(),
        0,
        &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
    );
    let projectile = combat
        .projectiles_snapshot()
        .into_iter()
        .next()
        .expect("DumbProjectile materializes");
    assert_eq!(projectile.speed, expected_speed_per_second);
    assert_eq!(
        projectile.flight_runtime.path_speed_per_frame,
        expected_speed_per_second / 30.0_f32,
        "the flight runtime converts its units/sec speed back to frame units",
    );
    assert_eq!(projectile.flight_runtime.path_segments, expected_segments);
    assert_eq!(projectile.flight_runtime.path.len(), expected_segments);
    let first_path_position = projectile.flight_runtime.path[0];

    let _ = combat.update_projectiles(
        1.0 / 30.0,
        &mut objects,
        &mut health_events,
        &mut _ownership_output,
    );
    let stepped = combat
        .projectiles_snapshot()
        .into_iter()
        .next()
        .expect("authored projectile remains in flight");
    assert_eq!(stepped.flight_runtime.step, 1);
    assert_eq!(stepped.position, first_path_position);
}

#[test]
fn parsed_minimum_weapon_speed_scales_in_logic_frames_before_materialization() {
    let mut combat = CombatSystem::new();
    let _combat_serial = combat_test_guard();

    let mut parsed = parse_test_weapon_speed();
    parsed.min_weapon_speed = 2.5;
    parsed.scale_weapon_speed = true;
    parsed.range = 375.0;
    parsed.min_range = 50.0;

    // Weapon.cpp:454 subtracts a quarter of the 10-unit pathfind cell
    // before DumbProjectileBehavior.cpp:351 uses the minimum range.
    let destination = Vec3::new(47.5, 0.0, 0.0);
    let mut pending = lifecycle_test_pending_projectile(
        parsed.effects.projectile_object.as_str(),
        None,
        destination,
    );
    pending.speed = parsed.projectile_speed;
    pending.speed_unit = ProjectileSpeedUnit::DistancePerLogicFrame;
    pending.min_weapon_speed = parsed.min_weapon_speed;
    pending.scale_weapon_speed = parsed.scale_weapon_speed;
    pending.attack_range = parsed.range;
    pending.min_attack_range = parsed.min_range;
    queue_projectile(&mut combat, pending);

    let objects = crate::game_logic::HostObjectStore::new();
    drain_pending_projectiles(
        &mut combat,
        objects.read(),
        0,
        &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
    );
    let projectile = combat
        .projectiles_snapshot()
        .into_iter()
        .next()
        .expect("scaled finite-speed shot materializes");
    assert_eq!(projectile.speed, 75.0, "minimum speed is 2.5 units/frame");
}

#[test]
fn missile_coordinate_shot_uses_half_lock_distance_after_arena_restore() {
    use crate::game_logic::weapon_bootstrap::HostMissilePhase;

    let _combat_serial = combat_test_guard();
    let mut combat = CombatSystem::new();
    let pending = lifecycle_test_pending_projectile(
        "PatriotMissile",
        None,
        Vec3::new(50.0, 0.0, 0.0),
    );
    queue_projectile(&mut combat, pending);
    let objects = crate::game_logic::HostObjectStore::new();
    drain_pending_projectiles(
        &mut combat,
        objects.read(),
        0,
        &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
    );
    let id = combat.projectiles_snapshot()[0].id;
    let p = combat.projectile_mut(id).unwrap();
    assert!(!p.is_homing, "a coordinate shot has no tracked object");
    assert_eq!(p.update(1.0 / 30.0, true), ProjectileStep::Alive);

    let bytes = generals_save::codec::encode(&combat.live_projectile_arena_snapshot()).unwrap();
    let arena: LiveProjectileArenaSnapshot = generals_save::codec::decode_exact(&bytes).unwrap();
    let mut restored = CombatSystem::new();
    restored.restore_live_projectile_arena(arena.validate().unwrap());
    for owner in [&mut combat, &mut restored] {
        let p = owner.projectile_mut(id).unwrap();
        assert_eq!(p.update(1.0 / 30.0, true), ProjectileStep::Alive);
        assert_eq!(
            p.flight_runtime.missile_phase,
            HostMissilePhase::Attack,
                "50 units is outside the 37.5-unit coordinate lock radius"
        );
    }
}

#[test]
fn missile_object_shot_keeps_full_tracking_lock_distance() {
    use crate::game_logic::weapon_bootstrap::HostMissilePhase;

    let _combat_serial = combat_test_guard();
    let target = ObjectId(42);
    let position = Vec3::new(50.0, 0.0, 0.0);
    let mut objects = crate::game_logic::HostObjectStore::new();
    objects.insert(target, make_obj("Target", target, Team::USA, position, &[], 1.0));
    let mut combat = CombatSystem::new();
    queue_projectile(
        &mut combat,
        lifecycle_test_pending_projectile("PatriotMissile", Some(target), position),
    );
    drain_pending_projectiles(
        &mut combat,
        objects.read(),
        0,
        &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
    );
    let id = combat.projectiles_snapshot()[0].id;
    let p = combat.projectile_mut(id).unwrap();
    assert!(p.is_homing);
    assert_eq!(p.update(1.0 / 30.0, true), ProjectileStep::Alive);
    assert_eq!(p.update(1.0 / 30.0, true), ProjectileStep::Alive);
    assert_eq!(p.flight_runtime.missile_phase, HostMissilePhase::Kill);
}

#[test]
fn materialized_missile_weapon_speed_is_normalized() {
    let mut combat = CombatSystem::new();
    let _combat_serial = combat_test_guard();

    crate::game_logic::weapon_bootstrap::ensure_host_weapon_store();
    let parsed = parse_test_weapon_speed();
    let expected_speed_per_frame = cpp_weapon_speed_per_frame_for_test(300.0);
    let expected_speed_per_second = expected_speed_per_frame * 30.0_f32;
    assert_eq!(parsed.projectile_speed, expected_speed_per_frame);
    let destination = Vec3::new(8.0, 0.0, 0.0);
    let mut pending = lifecycle_test_pending_projectile("PatriotMissile", None, destination);
    pending.speed = parsed.projectile_speed;
    pending.speed_unit = ProjectileSpeedUnit::DistancePerLogicFrame;
    queue_projectile(&mut combat, pending);

    let objects = crate::game_logic::HostObjectStore::new();
    drain_pending_projectiles(
        &mut combat,
        objects.read(),
        0,
        &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
    );
    let projectile_id = combat
        .projectiles_snapshot()
        .into_iter()
        .next()
        .expect("missile materializes")
        .id;
    let projectile = combat.projectile_mut(projectile_id).unwrap();
    assert_eq!(projectile.speed, expected_speed_per_second);
}

#[test]
fn projectileless_finite_speed_queues_delayed_damage() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let mut combat = CombatSystem::new();
    let _combat_serial = combat_test_guard();

    let _ = crate::game_logic::weapon_bootstrap::ensure_host_weapon_store();
    let parsed = parse_test_weapon_speed();
    const NAME: &str = "Hq0c9b4CombatRifleDelayed";
    let _ = gamelogic::weapon::with_weapon_store_mut(|store| {
        let mut template = generals_sim::weapon::WeaponDefinition::new(NAME.to_string());
        template.weapon_speed = parsed.projectile_speed;
        template.projectile_name.clear();
        template.primary_damage = 40.0;
        store.add_weapon_template(template);
    });
    let leftover_before = delayed_damage_count_for_test();

    let mut objects = crate::game_logic::HostObjectStore::new();
    objects.insert(
        ObjectId(502),
        make_obj(
            "GLARebel",
            ObjectId(502),
            Team::GLA,
            Vec3::new(100.0, 0.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    let hp0 = objects.get(&ObjectId(502)).unwrap().active_body_ledger.health.current;
    let mut pending =
        projectileless_pending(parsed.projectile_speed, Vec3::new(100.0, 0.0, 0.0), NAME);
    pending.detonation_fx_name = "FX_ProjectileOnly".into();
    pending.detonation_ocl_name = "OCL_ProjectileOnly".into();
    queue_projectile(&mut combat, pending);
    drain_pending_projectiles(
        &mut combat,
        objects.read(),
        20,
        &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
    );
    assert_eq!(
        combat.projectile_count(),
        0,
            "projectileless fire must not spawn a dummy CombatSystem projectile"
    );
    assert_eq!(
        delayed_damage_count_for_test(),
        leftover_before,
            "receiving Main delayed damage must not append a second Core delivery"
    );
    assert_eq!(live_projectileless_delayed_count_for_test(&combat), 1);

    // The parsed 300 * (1/30f) is one float beyond 10.0. With the
    // original REAL_TO_INT_CEIL bias, 100 / that speed still gives 10 frames.
    apply_ready_projectileless_delayed_damage(
        &mut combat,
        &mut objects,
        29,
        None,
        &mut health_events,
        &mut _ownership_output,
    );
    let hp_mid = objects.get(&ObjectId(502)).unwrap().active_body_ledger.health.current;
    assert_eq!(hp_mid, hp0, "damage waits travel frames");

    apply_ready_projectileless_delayed_damage(
        &mut combat,
        &mut objects,
        30,
        None,
        &mut health_events,
        &mut _ownership_output,
    );
    let hp1 = objects.get(&ObjectId(502)).unwrap().active_body_ledger.health.current;
    assert!(
        hp1 < hp0 - 1.0,
            "leftover delayed damage must apply on the live host ({hp0}->{hp1})"
    );
    assert_eq!(live_projectileless_delayed_count_for_test(&combat), 0);
    assert!(combat.take_impact_fx().is_empty(), "only projectiles run detonation effects");
}

#[test]
fn projectileless_subframe_delay_applies_same_frame() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let mut combat = CombatSystem::new();
    let _combat_serial = combat_test_guard();

    let leftover_before = delayed_damage_count_for_test();

    let mut objects = crate::game_logic::HostObjectStore::new();
    objects.insert(
        ObjectId(502),
        make_obj(
            "GLARebel",
            ObjectId(502),
            Team::GLA,
            Vec3::new(5.0, 0.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    let hp0 = objects.get(&ObjectId(502)).unwrap().active_body_ledger.health.current;
    queue_projectile(
        &mut combat,
        projectileless_pending(10.0, Vec3::new(5.0, 0.0, 0.0), "Hq0c9b4CombatRifleNow"),
    );
    drain_pending_projectiles(
        &mut combat,
        objects.read(),
        7,
        &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
    );
    assert_eq!(combat.projectile_count(), 0);
    assert_eq!(
        delayed_damage_count_for_test(),
        leftover_before,
            "sub-frame travel must dealDamageInternal now, not setDelayedDamage"
    );
    apply_ready_projectileless_delayed_damage(
        &mut combat,
        &mut objects,
        7,
        None,
        &mut health_events,
        &mut _ownership_output,
    );
    let hp1 = objects.get(&ObjectId(502)).unwrap().active_body_ledger.health.current;
    assert!(hp1 < hp0 - 1.0, "sub-frame projectileless must apply now");
}

#[test]
fn projectileless_delay_uses_unsigned_frame_wrap_not_saturating() {
    // Weapon.cpp:1060-1061 — UnsignedInt when = getFrame() + ceil(delay).
    // Saturating addition would pin near u32::MAX and never match C++ wrap.
    let mut combat = CombatSystem::new();
    let _combat_serial = combat_test_guard();
    let frame = u32::MAX - 2;
    let delay_whole = 5u32;
    let when = frame.wrapping_add(delay_whole);
    assert_eq!(when, 2, "C++ UnsignedInt addition wraps");
    assert_ne!(
        frame.saturating_add(delay_whole),
        when,
            "saturating addition must not be used for projectileless delay"
    );
    queue_delayed_impact_for_test(
        &mut combat,
        when,
        lifecycle_test_pending_projectile("WrapDelayShot", None, Vec3::ZERO),
        Vec3::ZERO,
    );
    assert_eq!(live_projectileless_delayed_count_for_test(&combat), 1);
    // Weapon.cpp:1593-1594 — unsigned curFrame >= when is already true after
    // wrap, so the entry is ready before the clock returns to `when`.
    let ready_early = take_ready_projectileless_delayed_damage(&mut combat, u32::MAX - 1);
    assert_eq!(ready_early.len(), 1);
    assert_eq!(ready_early[0].frame(), 2);
}

#[test]
fn delayed_damage_same_frame_callback_append_runs_before_update_returns() {
    // Weapon.cpp:1589-1604 — erase after dealDamageInternal and continue the
    // same list walk. Extract-all-then-apply would leave callback-appended
    // due entries until the next frame.
    let mut combat = CombatSystem::new();
    let _combat_serial = combat_test_guard();
    queue_delayed_impact_for_test(
        &mut combat,
        10,
        lifecycle_test_pending_projectile("DelaySeedShot", None, Vec3::ZERO),
        Vec3::ZERO,
    );
    let mut applied = Vec::new();
    drain_ready_projectileless_delayed(&mut combat, 10, |combat, shot| {
        let name = shot.pending.projectile_object_name.clone();
        applied.push(name.clone());
        if name == "DelaySeedShot" {
            queue_delayed_impact_for_test(
                combat,
                10,
                lifecycle_test_pending_projectile("DelayCallbackShot", None, Vec3::ZERO),
                Vec3::ZERO,
            );
        }
    });
    assert_eq!(
        applied,
        vec!["DelaySeedShot".to_string(), "DelayCallbackShot".to_string()],
            "same-frame callback append must fire in this WeaponStore::update"
    );
    assert_eq!(live_projectileless_delayed_count_for_test(&combat), 0);
}

#[test]
fn fire_at_projectileless_weapon_skips_dummy_projectile() {
    let mut _attack_output = crate::game_logic::host_attack_log::AttackEvents::default();

    let mut combat = CombatSystem::new();
    let _combat_serial = combat_test_guard();

    let _ = crate::game_logic::weapon_bootstrap::ensure_host_weapon_store();
    const NAME: &str = "Hq0c9b4CombatRifleFireAt";
    let leftover_before = delayed_damage_count_for_test();
    let _ = gamelogic::weapon::with_weapon_store_mut(|store| {
        let mut template = generals_sim::weapon::WeaponDefinition::new(NAME.to_string());
        template.weapon_speed = 10.0;
        template.projectile_name.clear();
        template.primary_damage = 15.0;
        store.add_weapon_template(template);
    });

    let mut tmpl = ThingTemplate::new("Hq0c9b4Shooter");
    tmpl.set_primary_weapon_name(NAME);
    tmpl.set_health(100.0);
    tmpl.add_kind_of(KindOf::Infantry);
    tmpl.add_kind_of(KindOf::Attackable);
    let mut atk = Object::new(tmpl, ObjectId(1), Team::USA);
    // C++ fireWeaponTemplate always fires at a live victim whose position
    // feeds the travel vector (Weapon.cpp:998-1003).  The Object-only
    // fire path resolves that stand-in from prev_victim_pos.
    atk.set_position(Vec3::ZERO);
    atk.set_prev_victim_pos(Some(Vec3::new(100.0, 0.0, 0.0)));
    atk.armament.weapon = Some(Weapon {
        damage: 15.0,
        range: 200.0,
        projectile_speed: 10.0,
        last_fire_time: -10.0,
        ..Weapon::default()
    });
    assert!(atk.fire_at(
        ObjectId(2),
        1.0,
        3,
        &mut combat,
        &mut _attack_output,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new())
    ));
    let mut objects = crate::game_logic::HostObjectStore::new();
    objects.insert(
        ObjectId(2),
        make_obj(
            "GLARebel",
            ObjectId(2),
            Team::GLA,
            Vec3::new(100.0, 0.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    // The same name in a different world is a laser. Applying the queued
    // shot under that world must still honor the original finite travel.
    let peer = gamelogic::system::engine_stores::new_world_services();
    gamelogic::system::engine_stores::with_world_services(&peer, || {
        crate::game_logic::weapon_bootstrap::ensure_host_weapon_store();
        gamelogic::weapon::with_weapon_store_mut(|store| {
            let mut template = generals_sim::weapon::WeaponDefinition::new(NAME.to_string());
            template.laser_name = "PeerLaser".to_owned();
            store.add_weapon_template(template);
        })
        .unwrap();
        assert!(gamelogic::weapon::with_weapon_store(|store| {
            store.find_weapon_template_ci(NAME).is_some_and(|rule| rule.is_laser())
        }).unwrap());
        drain_pending_projectiles(
            &mut combat,
            objects.read(),
            3,
            &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
        );
    });

    assert_eq!(combat.projectile_count(), 0);
    assert_eq!(delayed_damage_count_for_test(), leftover_before);
    assert!(take_ready_projectileless_delayed_damage(&mut combat, 3).is_empty());
    assert_eq!(live_projectileless_delayed_count_for_test(&combat), 1);
}

#[test]
fn unbound_weapon_uses_slot_damage_and_speed_without_peer_impact_rules() {
    let _combat_serial = combat_test_guard();
    let mut combat = CombatSystem::new();
    let mut output = crate::game_logic::host_attack_log::AttackEvents::default();
    let mut shooter = make_obj(
        "UnboundWeaponShooter",
        ObjectId(1),
        Team::USA,
        Vec3::ZERO,
        &[KindOf::Infantry, KindOf::Attackable],
        100.0,
    );
    shooter.set_prev_victim_pos(Some(Vec3::new(100.0, 0.0, 0.0)));

    // Set the name after constructing the object so it has no authored
    // WeaponSet entry. The peer's same-named rule belongs to its own world.
    const NAME: &str = "Lazr_UnboundShot";
    shooter.template_mut().set_primary_weapon_name(NAME);
    shooter.armament.weapon = Some(Weapon {
        damage: 15.0,
        range: 200.0,
        projectile_speed: 10.0,
        last_fire_time: -10.0,
        ..Weapon::default()
    });
    assert_eq!(shooter.weapon_name_for_slot(0), Some(NAME));
    assert!(shooter.borrow_selected_native_weapon_rule(0).is_none());

    let peer = gamelogic::system::engine_stores::new_world_services();
    gamelogic::system::engine_stores::with_world_services(&peer, || {
        crate::game_logic::weapon_bootstrap::ensure_host_weapon_store();
        gamelogic::weapon::with_weapon_store_mut(|store| {
            let mut rule = generals_sim::weapon::WeaponDefinition::new(NAME.to_owned());
            rule.weapon_speed = 100.0;
            rule.projectile_name = "PeerProjectile".to_owned();
            rule.capable_of_following_waypoint = true;
            rule.primary_damage = 90.0;
            rule.secondary_damage = 80.0;
            rule.secondary_damage_radius = 70.0;
            rule.shock_wave_amount = 60.0;
            rule.damage_type = generals_sim::damage::DamageType::Flame;
            rule.death_type = generals_sim::damage::DeathType::Burned;
            rule.damage_dealt_at_self_position = true;
            rule.die_on_detonate = true;
            rule.scatter_targets.push(generals_sim::weapon::Coord2D { x: 3.0, y: 4.0 });
            rule.scatter_target_scalar = 30.0;
            rule.scatter_radius = 40.0;
            rule.historic_bonus_count = 3;
            rule.historic_bonus_time = 90;
            rule.historic_bonus_radius = 20.0;
            rule.historic_bonus_weapon_name = "PeerFirestorm".into();
            rule.leech_range_weapon = true;
            store.add_weapon_template(rule);
        }).unwrap();
        assert_eq!(shooter.find_waypoint_following_capable_weapon_slot(), None);
        assert!(shooter.fire_at(
            ObjectId(2),
            1.0,
            3,
            &mut combat,
            &mut output,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        ));
    });

    let pending = combat.take_pending_projectiles();
    assert_eq!(pending.len(), 1);
    assert!(!pending[0].selected_weapon_is_laser);
    assert!(pending[0].projectile_object_name.is_empty());
    assert_eq!(pending[0].speed, 10.0);
    assert_eq!(pending[0].damage, 15.0);
    assert_eq!(pending[0].damage_type, DamageType::Explosive);
    assert_eq!(pending[0].death_type, crate::game_logic::host_usa_pilot::HostDeathType::Normal);
    assert_eq!(pending[0].secondary_damage, 0.0);
    assert_eq!(pending[0].secondary_damage_radius, 0.0);
    assert_eq!(pending[0].shock_wave_amount, 0.0);
    assert!(pending[0].self_damage_position.is_none());
    assert!(!pending[0].die_on_detonate);
    assert!(pending[0].scatter_table_offset.is_none());
    assert_eq!(pending[0].scatter_radius, 0.0);
    assert_eq!(pending[0].historic_bonus_count, 0);
    assert!(pending[0].historic_bonus_weapon.is_empty());
    assert!(!shooter.armament.firing.leech_range_active_primary);
}
