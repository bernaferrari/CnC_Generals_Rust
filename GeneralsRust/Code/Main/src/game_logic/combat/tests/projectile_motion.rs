use super::*;

#[test]
fn neutral_projectile_keeps_launch_ownership_across_reuse_and_restore() {
    let source = ObjectId(9_001);
    let mut objects = crate::game_logic::HostObjectStore::new();
    objects.insert(source, make_obj("Launcher", source, Team::Neutral, Vec3::ZERO, &[], 1.0));

    let mut pending = lifecycle_test_pending_projectile("TestProjectile", None, Vec3::X);
    pending.source_context.as_mut().unwrap().source_team = Team::Neutral;
    pending.detonation_ocl_name = "OCL_Impact".into();
    let mut original = CombatSystem::new();
    queue_projectile(&mut original, pending);
    objects.remove(&source);
    let mut replacement = make_obj("Replacement", source, Team::USA, Vec3::ZERO, &[], 1.0);
    replacement.owner_player_id = Some(42);
    objects.insert(source, replacement);
    drain_pending_projectiles(
        &mut original, objects.read(), 0,
        &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
    );
    let snapshot = original.live_projectile_arena_snapshot();
    assert_eq!(snapshot.projectiles.len(), 1);
    assert_eq!(snapshot.projectiles[0].source_owner_player_id, None);
    let mut restored = CombatSystem::new();
    restored.restore_live_projectile_arena(snapshot.validate().unwrap());
    let mut unrelated = CombatSystem::new();
    assert_eq!(unrelated.projectile_count(), 0);

    for combat in [&mut original, &mut restored] {
        let id = combat.projectiles_snapshot()[0].id;
        let impact = combat.prepare_projectile_step(
            id,
            ProjectileCallback::Update(1.0),
            ImpactWorld::fixture(&mut objects, 1, &mut Default::default()),
            None,
            &mut (),
        );
        assert_eq!(impact.retired, vec![id]);
        match &impact.damage[0] {
            DamageEvent::Area { shooter_team, shooter_owner_player_id, .. } => {
                assert_eq!(*shooter_team, Team::Neutral);
                assert_eq!(*shooter_owner_player_id, None);
            }
            _ => panic!("expected projectile splash"),
        }
        let impacts = combat.take_impact_fx();
        assert_eq!(impacts.len(), 1);
        let ProjectileDetonationSource::VirtualProjectile(impact) =
            &impacts[0].detonation_source
        else {
            panic!("expected virtual projectile detonation");
        };
        assert_eq!(impact.team, Team::Neutral);
        assert_eq!(impact.controller, None);
        assert_eq!(impacts[0].detonation_ocl_name, "OCL_Impact");
    }
    assert!(unrelated.take_impact_fx().is_empty());
}

#[test]
fn retail_dumb_projectile_expiry_detonates_through_pending_host_path() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let mut combat = CombatSystem::new();
    let _combat_serial = combat_test_guard();

    let mut objects = crate::game_logic::HostObjectStore::new();
    queue_projectile(
        &mut combat,
        lifecycle_test_pending_projectile(
            "RangerFlashBangGrenade",
            None,
            Vec3::new(10_000.0, 0.0, 0.0),
        ),
    );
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
        .expect("parsed DumbProjectile must materialize");
    assert_eq!(
        projectile.projectile_lifecycle,
        Some(
            crate::game_logic::weapon_bootstrap::HostProjectileLifecycle::DumbProjectile {
                max_lifespan_frames: 300,
                detonate_calls_kill: false,
            }
        )
    );

    for _ in 0..299 {
        let _ = combat.update_projectiles(
            1.0 / 30.0,
            &mut objects,
            &mut health_events,
            &mut _ownership_output,
        );
        assert_eq!(combat.projectile_count(), 1);
        assert!(combat.take_impact_fx().is_empty());
    }
    let _ = combat.update_projectiles(
        1.0 / 30.0,
        &mut objects,
        &mut health_events,
        &mut _ownership_output,
    );
    assert_eq!(combat.projectile_count(), 0);
    let impacts = combat.take_impact_fx();
    assert_eq!(impacts.len(), 1);
    assert_eq!(impacts[0].detonation_fx_name, "FX_AuthoredLifecycleImpact");
    assert!(
        impacts[0].position.x < 20.0,
            "expiry must detonate at its in-flight pose rather than the distant target"
    );
}

#[test]
fn retail_missile_fuel_detonation_and_target_loss_use_distinct_authored_paths() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let _combat_serial = combat_test_guard();

    // DragonTankFlameProjectile has FuelLifetime=350ms and
    // DetonateOnNoFuel=Yes in retail WeaponObjects.ini. C++ rounds that
    // duration up to 11 logic frames and invokes its detonation weapon.
    let mut fuel_combat = CombatSystem::new();
    let mut fuel_objects = crate::game_logic::HostObjectStore::new();
    queue_projectile(
        &mut fuel_combat,
        lifecycle_test_pending_projectile(
            "DragonTankFlameProjectile",
            None,
            Vec3::new(10_000.0, 0.0, 0.0),
        ),
    );
    drain_pending_projectiles(
        &mut fuel_combat,
        fuel_objects.read(),
        0,
        &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
    );
    for _ in 0..11 {
        let _ = fuel_combat.update_projectiles(
            1.0 / 30.0,
            &mut fuel_objects,
            &mut health_events,
            &mut _ownership_output,
        );
        assert_eq!(fuel_combat.projectile_count(), 1);
        assert!(fuel_combat.take_impact_fx().is_empty());
    }
    let _ = fuel_combat.update_projectiles(
        1.0 / 30.0,
        &mut fuel_objects,
        &mut health_events,
        &mut _ownership_output,
    );
    assert_eq!(
        fuel_combat.projectile_count(),
        1,
            "C++ MissileAIUpdate keeps the detonated object for KillSelfDelay"
    );
    assert_eq!(fuel_combat.take_impact_fx().len(), 1);
    for _ in 0..2 {
        let _ = fuel_combat.update_projectiles(
            1.0 / 30.0,
            &mut fuel_objects,
            &mut health_events,
            &mut _ownership_output,
        );
        assert_eq!(fuel_combat.projectile_count(), 1);
        assert!(fuel_combat.take_impact_fx().is_empty());
    }
    let _ = fuel_combat.update_projectiles(
        1.0 / 30.0,
        &mut fuel_objects,
        &mut health_events,
        &mut _ownership_output,
    );
    assert_eq!(fuel_combat.projectile_count(), 0);

    // PatriotMissile follows an object and has DetonateOnNoFuel=No. Its
    // C++ airborneTargetGone transition instead enters KILL_SELF for the
    // parsed three-frame delay, producing neither a guessed explosion nor
    // impact FX when that target vanishes.
    let target = ObjectId(9_002);
    let mut target_loss_combat = CombatSystem::new();
    let mut target_loss_objects = crate::game_logic::HostObjectStore::new();
    target_loss_objects.insert(
        target,
        make_obj(
            "LifecycleTarget",
            target,
            Team::GLA,
            Vec3::new(10_000.0, 0.0, 0.0),
            &[KindOf::Aircraft, KindOf::Attackable],
            5.0,
        ),
    );
    queue_projectile(
        &mut target_loss_combat,
        lifecycle_test_pending_projectile(
            "PatriotMissile",
            Some(target),
            Vec3::new(10_000.0, 0.0, 0.0),
        ),
    );
    drain_pending_projectiles(
        &mut target_loss_combat,
        target_loss_objects.read(),
        0,
        &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
    );
    let projectile = target_loss_combat
        .projectiles_snapshot()
        .into_iter()
        .next()
        .expect("parsed MissileAIUpdate must materialize");
    assert!(projectile.is_homing);
    target_loss_objects.remove(&target);
    for _ in 0..4 {
        let _ = target_loss_combat.update_projectiles(
            1.0 / 30.0,
            &mut target_loss_objects,
            &mut health_events,
            &mut _ownership_output,
        );
        assert_eq!(target_loss_combat.projectile_count(), 1);
        assert!(target_loss_combat.take_impact_fx().is_empty());
    }
    let _ = target_loss_combat.update_projectiles(
        1.0 / 30.0,
        &mut target_loss_objects,
        &mut health_events,
        &mut _ownership_output,
    );
    assert_eq!(target_loss_combat.projectile_count(), 0);
    assert!(target_loss_combat.take_impact_fx().is_empty());
}

#[test]
fn missile_kill_self_retires_the_published_projectile_at_its_deadline() {
    use crate::game_logic::GameLogic;
    use crate::presentation_frame::PresentationFrame;

    let mut owner = GameLogic::new();
    let id = owner.weapons.combat_system.fire_projectile(
        Vec3::ZERO,
        Vec3::new(1_000.0, 0.0, 0.0),
        &Weapon::default(),
        ObjectId(17),
        None,
        100.0,
    );
    let projectile = owner.weapons.combat_system.projectile_mut(id).expect("projectile");
    projectile.set_projectile_lifecycle(Some(
        crate::game_logic::weapon_bootstrap::HostProjectileLifecycle::Missile {
            try_to_follow_target: false,
            fuel_lifetime_frames: 0,
            detonate_on_no_fuel: false,
            detonate_calls_kill: false,
            kill_self_delay_frames: 3,
        },
    ));
    projectile.missile_kill_self_started_frame = Some(11);
    projectile.lifetime = 11.0 / 30.0;
    owner.timing.frame = 11;
    assert!(projectile.is_missile_kill_self_holding());
    let initial = PresentationFrame::try_build_from_logic(&mut owner, 0).unwrap();
    let observed = initial.effects.projectiles.iter().find(|row| row.id == id).unwrap();
    assert_eq!(observed.lifetime, 11.0 / 30.0);
    assert_eq!(
        owner.weapons.combat_system.projectile_mut(id).unwrap().lifetime,
        11.0 / 30.0,
            "observation must not integrate its receiving projectile"
    );

    for frame in 12..14 {
        owner.timing.frame = frame;
        let removed = owner.weapons.combat_system.update_projectiles_with_countermeasures(
            1.0 / 30.0,
            &mut owner.objects,
            None,
            frame,
            &mut owner.feedback.health_events,
            &mut owner.events.ownership_events,
        );
        assert!(removed.is_empty());
        assert!(owner.weapons.combat_system.take_impact_fx().is_empty());
        let current = PresentationFrame::try_build_from_logic(&mut owner, 0).unwrap();
        let held = current.effects.projectiles.iter().find(|row| row.id == id).unwrap();
        assert_eq!(held.position, observed.position);
        assert_eq!(held.target_position, observed.target_position);
        assert_eq!(held.velocity, observed.velocity);
        assert!((held.lifetime - frame as f32 / 30.0).abs() < 1e-6);
    }
    owner.timing.frame = 14;
    let removed = owner.weapons.combat_system.update_projectiles_with_countermeasures(
        1.0 / 30.0,
        &mut owner.objects,
        None,
        owner.timing.frame,
        &mut owner.feedback.health_events,
        &mut owner.events.ownership_events,
    );
    assert_eq!(removed, vec![id]);
    assert_eq!(owner.weapons.combat_system.projectile_count(), 0);
    assert!(
        owner.weapons.combat_system.take_impact_fx().is_empty(),
            "KILL_SELF retirement must not detonate"
    );
    let retired = PresentationFrame::try_build_from_logic(&mut owner, 0).unwrap();
    assert!(retired.effects.projectiles.iter().all(|row| row.id != id));
    assert_eq!(observed.lifetime, 11.0 / 30.0);
    assert_eq!(owner.weapons.combat_system.projectile_count(), 0);
}

#[test]
fn projectile_hits_intervening_structure() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let _combat_serial = combat_test_guard();

    let mut objects = crate::game_logic::HostObjectStore::new();
    let atk = ObjectId(1);
    let wall = ObjectId(2);
    let tgt = ObjectId(3);
    objects.insert(
        atk,
        make_obj(
            "PrAtk",
            atk,
            Team::USA,
            Vec3::new(0.0, 5.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    objects.insert(
        wall,
        make_obj(
            "PrWall",
            wall,
            Team::Neutral,
            Vec3::new(40.0, 0.0, 0.0),
            &[KindOf::Structure],
            20.0,
        ),
    );
    objects.insert(
        tgt,
        make_obj(
            "PrTgt",
            tgt,
            Team::GLA,
            Vec3::new(80.0, 5.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    let mut combat = CombatSystem::new();
    let w = Weapon {
        damage: 40.0,
        range: 200.0,
        projectile_speed: 40.0,
        ..Weapon::default()
    };
    combat.fire_projectile(
        Vec3::new(0.0, 5.0, 0.0),
        Vec3::new(80.0, 5.0, 0.0),
        &w,
        atk,
        Some(tgt),
        40.0,
    );
    let wall_hp0 = objects.get(&wall).unwrap().active_body_ledger.health.current;
    let tgt_hp0 = objects.get(&tgt).unwrap().active_body_ledger.health.current;
    for _ in 0..120 {
        let _ = combat.update_projectiles(
            1.0 / 30.0,
            &mut objects,
            &mut health_events,
            &mut _ownership_output,
        );
        if combat.projectile_count() == 0 {
            break;
        }
    }
    let wall_hp1 = objects.get(&wall).unwrap().active_body_ledger.health.current;
    let tgt_hp1 = objects.get(&tgt).unwrap().active_body_ledger.health.current;
    assert!(
        wall_hp1 < wall_hp0 - 1.0,
            "intervening structure must take projectile damage (wall {wall_hp0}->{wall_hp1})"
    );
    assert!(
        (tgt_hp1 - tgt_hp0).abs() < 0.01,
            "target behind wall must not be hit (tgt {tgt_hp0}->{tgt_hp1})"
    );
}

#[test]
fn aa_projectile_detonates_on_intervening_building() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let _combat_serial = combat_test_guard();

    let mut objects = crate::game_logic::HostObjectStore::new();
    let atk = ObjectId(21);
    let factory = ObjectId(22);
    let jet = ObjectId(23);
    objects.insert(
        atk,
        make_obj(
            "AaAtk",
            atk,
            Team::USA,
            Vec3::new(0.0, 5.0, 0.0),
            &[KindOf::Structure, KindOf::Attackable],
            5.0,
        ),
    );
    objects.insert(
        factory,
        make_obj(
            "AaFactory",
            factory,
            Team::Neutral,
            Vec3::new(40.0, 0.0, 0.0),
            &[KindOf::Structure],
            20.0,
        ),
    );
    objects.insert(
        jet,
        make_obj(
            "AaJet",
            jet,
            Team::GLA,
            Vec3::new(80.0, 20.0, 0.0),
            &[KindOf::Aircraft, KindOf::Attackable],
            5.0,
        ),
    );
    objects.get_mut(&jet).unwrap().status.airborne_target = true;
    let mut combat = CombatSystem::new();
    let w = Weapon {
        damage: 40.0,
        range: 200.0,
        projectile_speed: 40.0,
        can_target_air: true,
        ..Weapon::default()
    };
    combat.fire_projectile(
        Vec3::new(0.0, 5.0, 0.0),
        Vec3::new(80.0, 20.0, 0.0),
        &w,
        atk,
        Some(jet),
        40.0,
    );
    let factory_hp0 = objects.get(&factory).unwrap().active_body_ledger.health.current;
    let jet_hp0 = objects.get(&jet).unwrap().active_body_ledger.health.current;
    for _ in 0..120 {
        let _ = combat.update_projectiles(
            1.0 / 30.0,
            &mut objects,
            &mut health_events,
            &mut _ownership_output,
        );
        if combat.projectile_count() == 0 {
            break;
        }
    }
    let factory_hp1 = objects.get(&factory).unwrap().active_body_ledger.health.current;
    let jet_hp1 = objects.get(&jet).unwrap().active_body_ledger.health.current;
    assert!(
        factory_hp1 < factory_hp0 - 1.0,
            "AA shot must detonate on intervening building ({factory_hp0}->{factory_hp1})"
    );
    assert!(
        (jet_hp1 - jet_hp0).abs() < 0.01,
            "jet behind factory must not be hit ({jet_hp0}->{jet_hp1})"
    );
}

#[test]
fn projectile_skips_own_structure_unless_controlled_bit() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let _combat_serial = combat_test_guard();

    let mut objects = crate::game_logic::HostObjectStore::new();
    let atk = ObjectId(91);
    let factory = ObjectId(92);
    let tgt = ObjectId(93);
    objects.insert(
        atk,
        make_obj(
            "OwnAtk",
            atk,
            Team::USA,
            Vec3::new(0.0, 5.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    objects.insert(
        factory,
        make_obj(
            "OwnFactory",
            factory,
            Team::USA,
            Vec3::new(40.0, 0.0, 0.0),
            &[KindOf::Structure],
            20.0,
        ),
    );
    objects.insert(
        tgt,
        make_obj(
            "OwnTgt",
            tgt,
            Team::GLA,
            Vec3::new(80.0, 5.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    objects.get_mut(&atk).unwrap().owner_player_id = Some(1);
    objects.get_mut(&factory).unwrap().owner_player_id = Some(1);
    objects.get_mut(&tgt).unwrap().owner_player_id = Some(2);

    let factory0 = objects.get(&factory).unwrap().active_body_ledger.health.current;
    let tgt0 = objects.get(&tgt).unwrap().active_body_ledger.health.current;

    let mut combat = CombatSystem::new();
    let w = Weapon {
        damage: 40.0,
        range: 200.0,
        projectile_speed: 40.0,
        ..Weapon::default()
    };
    let pid = combat.fire_projectile(
        Vec3::new(0.0, 5.0, 0.0),
        Vec3::new(80.0, 5.0, 0.0),
        &w,
        atk,
        Some(tgt),
        40.0,
    );
    if let Some(p) = combat.projectile_mut(pid) {
        p.projectile_collides = crate::game_logic::weapon_bootstrap::PROJECTILE_COLLIDE_DEFAULT;
        p.source_owner_player_id = Some(1);
        p.source_team = Team::USA;
    }
    for _ in 0..120 {
        let _ = combat.update_projectiles(
            1.0 / 30.0,
            &mut objects,
            &mut health_events,
            &mut _ownership_output,
        );
        if combat.projectile_count() == 0 {
            break;
        }
    }
    let factory1 = objects.get(&factory).unwrap().active_body_ledger.health.current;
    let tgt1 = objects.get(&tgt).unwrap().active_body_ledger.health.current;
    assert_eq!(
        factory1, factory0,
            "own factory must not intercept without CONTROLLED_STRUCTURES"
    );
    assert!(
        tgt1 < tgt0 - 1.0,
            "shot must pass through own factory to the target"
    );

    objects.get_mut(&factory).unwrap().active_body_ledger.health.current = factory0;
    objects.get_mut(&tgt).unwrap().active_body_ledger.health.current = tgt0;
    let pid = combat.fire_projectile(
        Vec3::new(0.0, 5.0, 0.0),
        Vec3::new(80.0, 5.0, 0.0),
        &w,
        atk,
        Some(tgt),
        40.0,
    );
    if let Some(p) = combat.projectile_mut(pid) {
        p.projectile_collides =
            crate::game_logic::weapon_bootstrap::PROJECTILE_COLLIDE_CONTROLLED_STRUCTURES;
        p.source_owner_player_id = Some(1);
        p.source_team = Team::USA;
    }
    for _ in 0..120 {
        let _ = combat.update_projectiles(
            1.0 / 30.0,
            &mut objects,
            &mut health_events,
            &mut _ownership_output,
        );
        if combat.projectile_count() == 0 {
            break;
        }
    }
    let factory2 = objects.get(&factory).unwrap().active_body_ledger.health.current;
    let tgt2 = objects.get(&tgt).unwrap().active_body_ledger.health.current;
    assert!(
        factory2 < factory0 - 1.0,
            "CONTROLLED_STRUCTURES must intercept own factory"
    );
    assert!(
        (tgt2 - tgt0).abs() < 0.01,
            "target behind own factory must not be hit when collide-controlled"
    );
}

#[test]
fn projectile_reaches_target_without_wall() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let _combat_serial = combat_test_guard();

    let mut objects = crate::game_logic::HostObjectStore::new();
    let atk = ObjectId(10);
    let tgt = ObjectId(11);
    objects.insert(
        atk,
        make_obj(
            "PrAtk2",
            atk,
            Team::USA,
            Vec3::new(0.0, 5.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    objects.insert(
        tgt,
        make_obj(
            "PrTgt2",
            tgt,
            Team::GLA,
            Vec3::new(30.0, 5.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    let mut combat = CombatSystem::new();
    let w = Weapon {
        damage: 40.0,
        range: 200.0,
        projectile_speed: 200.0,
        ..Weapon::default()
    };
    combat.fire_projectile(
        Vec3::new(0.0, 5.0, 0.0),
        Vec3::new(30.0, 5.0, 0.0),
        &w,
        atk,
        Some(tgt),
        200.0,
    );
    let tgt_hp0 = objects.get(&tgt).unwrap().active_body_ledger.health.current;
    for _ in 0..60 {
        let _ = combat.update_projectiles(
            1.0 / 30.0,
            &mut objects,
            &mut health_events,
            &mut _ownership_output,
        );
        if combat.projectile_count() == 0 {
            break;
        }
    }
    let tgt_hp1 = objects.get(&tgt).unwrap().active_body_ledger.health.current;
    assert!(
        tgt_hp1 < tgt_hp0 - 1.0,
            "open-field projectile must still hit target ({tgt_hp0}->{tgt_hp1})"
    );
}
