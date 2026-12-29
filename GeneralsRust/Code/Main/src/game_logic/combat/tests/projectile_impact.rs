use super::*;

#[test]
fn delayed_and_flying_splash_share_payload_but_resolve_sources_at_different_times() {
    use generals_sim::object::ObjectStatusTypes::Aflame;

    let _serial = combat_test_guard();
    let objects = crate::game_logic::HostObjectStore::new();
    let mut combat = CombatSystem::new();
    let at = Vec3::new(50.0, 0.0, 0.0);
    let mut shot = lifecycle_test_pending_projectile("PatriotMissile", None, at);
    shot.source_context.as_mut().unwrap().source_owner_player_id = Some(3);
    shot.damage_type = DamageType::Bullet;
    shot.damage_status_type = Some(Aflame);
    shot.secondary_damage = 7.0;
    shot.secondary_damage_radius = 16.0;
    shot.shock_wave_amount = 3.0;
    shot.radius_damage_angle = 0.75;
    queue_projectile(&mut combat, shot.clone());
    drain_pending_projectiles(
        &mut combat,
        objects.read(),
        0,
        &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
    );
    let projectile = combat.projectiles_snapshot()[0];
    let moving = CombatSystem::splash_area_event(projectile, objects.read(), at, true);

    // No launcher remains at impact. A physical missile still owns its
    // radius filters, while projectileless splash has no live source.
    shot.projectile_object_name.clear();
    let delayed = LiveProjectilelessDelayedDamage::new(4, shot, at, None);
    let events = combat.prepare_projectileless_delayed_shot(&delayed, objects.read(), 4, 0);
    assert_eq!(events.len(), 1);
    for (event, owner) in [(&moving, Some(3)), (&events[0], None)] {
        let DamageEvent::Area {
            damage_type,
            damage_status_type,
            secondary_damage,
            secondary_radius,
            shock_wave_amount,
            radius_damage_angle,
            shooter_owner_player_id,
            radius_source_present,
            ..
        } = event
        else {
            panic!("expected splash damage")
        };
        assert_eq!(*damage_type, DamageType::Bullet);
        assert_eq!(*damage_status_type, Some(Aflame));
        assert_eq!((*secondary_damage, *secondary_radius), (7.0, 16.0));
        assert_eq!((*shock_wave_amount, *radius_damage_angle), (3.0, 0.75));
        assert_eq!(*shooter_owner_player_id, owner);
        assert_eq!(*radius_source_present, owner.is_some());
    }
    assert_eq!(combat.projectile_count(), 1);
    assert!(combat.take_impact_fx().is_empty());
}

#[test]
fn projectile_splash_damages_nearby() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let _combat_serial = combat_test_guard();

    let mut objects = crate::game_logic::HostObjectStore::new();
    let atk = ObjectId(20);
    let tgt = ObjectId(21);
    let near = ObjectId(22);
    objects.insert(
        atk,
        make_obj(
            "SpAtk",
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
            "SpTgt",
            tgt,
            Team::GLA,
            Vec3::new(20.0, 5.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    objects.insert(
        near,
        make_obj(
            "SpNear",
            near,
            Team::GLA,
            Vec3::new(25.0, 5.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    let mut combat = CombatSystem::new();
    let w = Weapon {
        damage: 50.0,
        range: 200.0,
        projectile_speed: 500.0,
        splash_radius: 15.0,
        ..Weapon::default()
    };
    combat.fire_projectile(
        Vec3::new(0.0, 5.0, 0.0),
        Vec3::new(20.0, 5.0, 0.0),
        &w,
        atk,
        Some(tgt),
        500.0,
    );
    let tgt0 = objects.get(&tgt).unwrap().active_body_ledger.health.current;
    let near0 = objects.get(&near).unwrap().active_body_ledger.health.current;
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
    let tgt1 = objects.get(&tgt).unwrap().active_body_ledger.health.current;
    let near1 = objects.get(&near).unwrap().active_body_ledger.health.current;
    assert!(tgt1 < tgt0 - 1.0, "splash center must damage target");
    assert!(
        near1 < near0 - 1.0,
            "nearby unit within splash_radius must take area damage ({near0}->{near1})"
    );
}

/// C++ Weapon.cpp:1438 dealDamageInternal: amount is primaryDamage inside
/// primaryRadius and secondaryDamage outside it. No quadratic falloff.
#[test]
fn projectile_splash_is_flat_primary_not_quadratic() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let _combat_serial = combat_test_guard();

    let mut objects = crate::game_logic::HostObjectStore::new();
    let atk = ObjectId(70);
    let tgt = ObjectId(71);
    let edge = ObjectId(72);
    objects.insert(
        atk,
        make_obj(
            "StepAtk",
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
            "StepTgt",
            tgt,
            Team::GLA,
            Vec3::new(20.0, 5.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    objects.insert(
        edge,
        make_obj(
            "StepEdge",
            edge,
            Team::GLA,
            Vec3::new(24.0, 5.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    let mut combat = CombatSystem::new();
    let w = Weapon {
        damage: 50.0,
        range: 200.0,
        projectile_speed: 500.0,
        splash_radius: 10.0,
        ..Weapon::default()
    };
    combat.fire_projectile(
        Vec3::new(0.0, 5.0, 0.0),
        Vec3::new(20.0, 5.0, 0.0),
        &w,
        atk,
        Some(tgt),
        500.0,
    );
    let tgt0 = objects.get(&tgt).unwrap().active_body_ledger.health.current;
    let edge0 = objects.get(&edge).unwrap().active_body_ledger.health.current;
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
    let tgt1 = objects.get(&tgt).unwrap().active_body_ledger.health.current;
    let edge1 = objects.get(&edge).unwrap().active_body_ledger.health.current;
    let tgt_lost = tgt0 - tgt1;
    let edge_lost = edge0 - edge1;
    assert!(
        (tgt_lost - 50.0).abs() < 0.1,
            "center of primary ring takes full PrimaryDamage, lost={tgt_lost}"
    );
    assert!(
        (edge_lost - 50.0).abs() < 0.1,
            "edge of primary ring still takes full PrimaryDamage (Weapon.cpp:1438), lost={edge_lost}"
    );
    assert_eq!(
        objects.get(&tgt).unwrap().condition.damage.last_damage_source,
        Some(atk),
            "splash must stamp launcher as last_damage_source"
    );
}

#[test]
fn instant_hit_laser_damages_same_frame() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let _combat_serial = combat_test_guard();
    let mut objects = crate::game_logic::HostObjectStore::new();
    let atk = ObjectId(30);
    let tgt = ObjectId(31);
    objects.insert(
        atk,
        make_obj(
            "LasAtk",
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
            "LasTgt",
            tgt,
            Team::GLA,
            Vec3::new(50.0, 5.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    let mut combat = CombatSystem::new();
    let w = Weapon {
        damage: 40.0,
        range: 200.0,
        projectile_speed: 0.0, // instant residual
        ..Weapon::default()
    };
    combat.fire_projectile(
        Vec3::new(0.0, 5.0, 0.0),
        Vec3::new(50.0, 5.0, 0.0),
        &w,
        atk,
        Some(tgt),
        0.0,
    );
    let hp0 = objects.get(&tgt).unwrap().active_body_ledger.health.current;
    let _ = combat.update_projectiles(
        1.0 / 30.0,
        &mut objects,
        &mut health_events,
        &mut _ownership_output,
    );
    let hp1 = objects.get(&tgt).unwrap().active_body_ledger.health.current;
    assert!(
        hp1 < hp0 - 1.0,
            "instant laser must damage on first projectile step ({hp0}->{hp1})"
    );
    assert_eq!(
        combat.projectile_count(),
        0,
            "instant projectile should resolve and clear"
    );
}

#[test]
fn homing_projectile_tracks_moving_target() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let _combat_serial = combat_test_guard();

    let mut objects = crate::game_logic::HostObjectStore::new();
    let atk = ObjectId(40);
    let tgt = ObjectId(41);
    objects.insert(
        atk,
        make_obj(
            "HomAtk",
            atk,
            Team::USA,
            Vec3::new(0.0, 0.0, 0.0),
            &[KindOf::Vehicle, KindOf::Attackable],
            5.0,
        ),
    );
    objects.insert(
        tgt,
        make_obj(
            "HomTgt",
            tgt,
            Team::GLA,
            Vec3::new(30.0, 0.0, 0.0),
            &[KindOf::Aircraft, KindOf::Attackable],
            5.0,
        ),
    );
    objects.get_mut(&tgt).unwrap().status.airborne_target = true;
    let mut combat = CombatSystem::new();
    // Aim at a stale point. The target will drift +Z away from a ballistic shot.
    let id = combat.projectiles.allocate_standalone();
    combat.projectiles.admit(Projectile::fired(
        id,
        Vec3::ZERO,
        Vec3::new(30.0, 0.0, 0.0),
        30.0,
        Weapon::default().splash_radius,
        atk,
        Some(tgt),
        80.0,
        true,
    ));
    assert!(
        combat
            .get_projectiles()
            .values()
            .next()
            .map(|p| p.is_homing)
            .unwrap_or(false),
            "projectile must be marked homing"
    );
    // Drift target off the initial aim line.
    for step in 0..120 {
        if let Some(o) = objects.get_mut(&tgt) {
            // Move +Z so a non-homing shot at (30,0,0) would miss.
            o.set_position(Vec3::new(30.0, 0.0, (step as f32) * 0.35));
        }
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
    let hp = objects.get(&tgt).unwrap().active_body_ledger.health.current;
    assert!(
        hp < 200.0 - 1.0,
            "homing missile must hit target that drifted off aim line (hp={hp})"
    );
}

#[test]
fn projectile_impact_queues_detonation_fx() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let _combat_serial = combat_test_guard();
    let mut combat = CombatSystem::new();
    let mut objects = crate::game_logic::HostObjectStore::new();
    let shooter = ObjectId(1);
    let target = ObjectId(2);
    let mut t = Object::new_simple(
        target,
        crate::game_logic::ObjectType::Infantry,
        "GLARebel".to_string(),
    );
    t.set_position(Vec3::new(5.0, 0.0, 0.0));
    objects.insert(target, t);

    // Instant residual: same-frame impact (ProjectileDetonationFX at hit).
    let pid = combat.fire_projectile(
        Vec3::ZERO,
        Vec3::new(5.0, 0.0, 0.0),
        &Weapon {
            damage: 10.0,
            range: 100.0,
            min_range: 0.0,
            reload_time: 1.0,
            last_fire_time: 0.0,
            last_fire_frame: 0,
            ammo: None,
            clip_size: 0,
            clip_reload_time: 0.0,
            can_target_air: true,
            can_target_ground: true,
            projectile_speed: 0.0,
            pre_attack_delay: 0.0,
            splash_radius: 0.0,
            suspend_fx_frame: 0,
            reloading_clip: false,
            last_bonus_rof: 0.0,
            next_fire_frame: 0,
            reload_started_frame: 0,
            frame_clock_active: false,
            frame_clock_status: Default::default(),
        },
        shooter,
        Some(target),
        0.0,
    );
    if let Some(p) = combat.projectile_mut(pid) {
        p.detonation_fx_name = "FX_GenericTankShellDetonation".into();
        p.detonation_ocl_name = "OCL_FireFieldSmall".into();
    }
    let _ = combat.update_projectiles(
        1.0 / 30.0,
        &mut objects,
        &mut health_events,
        &mut _ownership_output,
    );
    let fx = combat.take_impact_fx();
    assert_eq!(fx.len(), 1, "impact must queue detonation fx");
    assert_eq!(fx[0].detonation_fx_name, "FX_GenericTankShellDetonation");
    assert_eq!(fx[0].detonation_ocl_name, "OCL_FireFieldSmall");
    assert_eq!(fx[0].target_id, Some(target));
}

#[test]
fn garrison_hit_kill_fx_uses_do_fx_obj_not_detonation_pos() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let _combat_serial = combat_test_guard();
    let mut combat = CombatSystem::new();
    let mut objects = crate::game_logic::HostObjectStore::new();
    let shooter = ObjectId(1);
    let building = ObjectId(2);
    let occupant = ObjectId(3);

    let mut rider = Object::new_simple(
        occupant,
        crate::game_logic::ObjectType::Infantry,
        "GLARebel".to_string(),
    );
    rider.set_position(Vec3::new(5.0, 0.0, 0.0));
    objects.insert(occupant, rider);

    let mut bunker = Object::new_simple(
        building,
        crate::game_logic::ObjectType::Building,
        "CivilianBuilding".to_string(),
    );
    bunker.set_position(Vec3::new(5.0, 0.0, 0.0));
    bunker.template_mut().transport.contain_module.kind = crate::game_logic::ContainModuleKind::Garrison;
    bunker.template_mut().transport.garrison_contain_max = Some(5);
    let mut bd = crate::game_logic::buildings::BuildingData::new(
        crate::game_logic::buildings::BuildingType::Bunker,
    );
    bd.garrisoned_units = vec![occupant];
    bunker.work.building_data = Some(Box::new(bd));
    objects.insert(building, bunker);

    let pid = combat.fire_projectile(
        Vec3::ZERO,
        Vec3::new(5.0, 0.0, 0.0),
        &Weapon {
            damage: 10.0,
            range: 100.0,
            min_range: 0.0,
            reload_time: 1.0,
            last_fire_time: 0.0,
            last_fire_frame: 0,
            ammo: None,
            clip_size: 0,
            clip_reload_time: 0.0,
            can_target_air: true,
            can_target_ground: true,
            projectile_speed: 0.0,
            pre_attack_delay: 0.0,
            splash_radius: 0.0,
            suspend_fx_frame: 0,
            reloading_clip: false,
            last_bonus_rof: 0.0,
            next_fire_frame: 0,
            reload_started_frame: 0,
            frame_clock_active: false,
            frame_clock_status: Default::default(),
        },
        shooter,
        Some(building),
        0.0,
    );
    if let Some(p) = combat.projectile_mut(pid) {
        p.flight = Some(
            crate::game_logic::weapon_bootstrap::HostProjectileFlight::Dumb(
                crate::game_logic::weapon_bootstrap::HostDumbProjectileFlight {
                    garrison_hit_kill_count: 1,
                    garrison_hit_kill_fx: "FX_FlashBang".into(),
                    ..Default::default()
                },
            ),
        );
        p.detonation_fx_name = "FX_ShouldNotPlay".into();
    }
    let _ = combat.update_projectiles(
        1.0 / 30.0,
        &mut objects,
        &mut health_events,
        &mut _ownership_output,
    );
    assert_eq!(
        combat.projectile_count(),
        0,
            "garrison clear must consume the projectile without detonation"
    );
    let fx = combat.take_impact_fx();
    assert!(
        fx.is_empty(),
            "GarrisonHitKillFX must not queue Weapon.cpp detonation pos form, got {fx:?}"
    );
    let rider = objects.get(&occupant).expect("occupant");
    assert!(
        !rider.is_alive(),
            "GarrisonHitKillCount must still kill the occupant"
    );
    assert!(
        objects
            .get(&building)
            .expect("building")
            .contained_units()
            .is_empty()
    );
}

#[test]
fn missile_calls_on_die_uses_receiving_definition_and_not_global_name_lookup() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let _combat_serial = combat_test_guard();
    let mut combat = CombatSystem::new();
    let mut objects = crate::game_logic::HostObjectStore::new();
    let shooter = ObjectId(1);
    let target = ObjectId(2);
    let mut t = Object::new_simple(
        target,
        crate::game_logic::ObjectType::Infantry,
        "GLARebel".to_string(),
    );
    t.set_position(Vec3::new(5.0, 0.0, 0.0));
    t.active_body_ledger.health.current = 1.0;
    t.active_body_ledger.health.maximum = 1.0;
    objects.insert(target, t);

    let pid = combat.fire_projectile(
        Vec3::ZERO,
        Vec3::new(5.0, 0.0, 0.0),
        &Weapon {
            damage: 50.0,
            range: 100.0,
            min_range: 0.0,
            reload_time: 1.0,
            last_fire_time: 0.0,
            last_fire_frame: 0,
            ammo: None,
            clip_size: 0,
            clip_reload_time: 0.0,
            can_target_air: true,
            can_target_ground: true,
            projectile_speed: 0.0,
            pre_attack_delay: 0.0,
            splash_radius: 0.0,
            suspend_fx_frame: 0,
            reloading_clip: false,
            last_bonus_rof: 0.0,
            next_fire_frame: 0,
            reload_started_frame: 0,
            frame_clock_active: false,
            frame_clock_status: Default::default(),
        },
        shooter,
        Some(target),
        0.0,
    );
    if let Some(p) = combat.projectile_mut(pid) {
        p.death_type = crate::game_logic::host_usa_pilot::HostDeathType::Exploded;
        p.die_on_detonate = true;
        p.projectile_object_name = "ScudStormMissile".into();
    }
    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(
            "Object ScudStormMissile\nBehavior = FXListDie MissileDie\nDeathFX = FX_AuthoredMissileDie\nEnd\nEnd\n",
            "receiving projectile die test",
        )
        .expect("parse receiving projectile definition");
    let receiving = crate::assets::ReceivingObjectDefinitions::new(
        parser.get_all_definitions().clone().into_iter(),
    );
    let mut peer_parser = crate::assets::IniParser::new();
    peer_parser
        .parse_ini_content(
            "Object ScudStormMissile\nBehavior = FXListDie MissileDie\nDeathFX = FX_PeerMissileDie\nEnd\nEnd\n",
            "peer projectile die test",
        )
        .expect("parse peer projectile definition");
    let peer_receiving = crate::assets::ReceivingObjectDefinitions::new(
        peer_parser.get_all_definitions().clone().into_iter(),
    );
    let peer_projectile = combat
        .projectile_mut(pid)
        .expect("same numeric projectile id in peer")
        .clone();
    let peer_death = CombatSystem::collect_virtual_projectile_death(
        &peer_projectile,
        Some(&peer_receiving),
    )
    .expect("receiving projectile defines Die callbacks");
    assert!(peer_death.effects.iter().any(
        |effect| matches!(effect, ProjectileDieEffect::Fx { name, .. } if name == "FX_PeerMissileDie"),
    ));
    assert!(
        CombatSystem::collect_virtual_projectile_death(&peer_projectile, None).is_none(),
            "missing receiving definitions fail closed"
    );
    let impact = combat.prepare_projectile_step(
        pid,
        ProjectileCallback::Update(1.0 / 30.0),
        ImpactWorld {
            receiving_objects: Some(&receiving),
            ..ImpactWorld::fixture(&mut objects, 0, &mut _ownership_output)
        },
        None,
        &mut (),
    );
    combat.apply_damage_events(
        &impact.damage,
        &mut objects,
        None,
        None,
        0,
        &mut health_events,
        &mut _ownership_output,
    );
    let victim = objects.get(&target).expect("victim");
    assert_eq!(
        victim.status.death.kind,
        crate::game_logic::host_usa_pilot::HostDeathType::Exploded,
            "MissileCallsOnDie must not remap victim DeathType"
    );
    let death = impact.virtual_death.expect("authored missile Die callbacks");
    assert!(
        death.effects.iter().any(|effect| matches!(effect, ProjectileDieEffect::Fx { name, .. } if name == "FX_AuthoredMissileDie")),
            "authored missile FXListDie must fire on die_on_detonate"
    );
    assert!(
        !death.effects.iter().any(|effect| matches!(effect, ProjectileDieEffect::Fx { name, .. } if name == "FX_ScudMissileDie")),
            "must not invent a projectile FX from its name"
    );
}

#[test]
fn pending_projectile_preserves_exhaust_and_frozen_fire_effect_context() {
    let mut combat = CombatSystem::new();
    let _combat_serial = combat_test_guard();
    let objects = crate::game_logic::HostObjectStore::new();
    queue_projectile(&mut combat, PendingProjectile {
        shooter_id: ObjectId(1),
        shooter_pos: Vec3::ZERO,
        self_damage_position: None,
        selected_weapon_is_laser: false,
        stream_binding: None,
        source_context: Some(ProjectileLaunchContext {
            source_team: Team::China,
            projectile_team_id: None,
            source_owner_player_id: None,
            source_veterancy: crate::game_logic::VeterancyLevel::Heroic,
            source_orientation: std::f32::consts::FRAC_PI_2,
            source_velocity: Vec3::new(12.0, 0.0, -4.0),
            launch_transform: None,
            launcher_bonus_mask: 0,
        }),
        target_id: Some(ObjectId(2)),
        target_pos: Some(Vec3::new(10.0, 0.0, 0.0)),
        damage: 10.0,
        speed: 100.0,
        speed_unit: ProjectileSpeedUnit::DistancePerSecond,
        splash_radius: 24.0,
        is_homing: false,
        damage_type: DamageType::Explosive,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType::Normal,
        projectile_object_name: "GenericTankShell".into(),
        projectile_lifecycle: None,
        fire_fx_name: "FX_HeroicGenericTankGunNoTracer".into(),
        fire_ocl_name: "OCL_FireFieldSmall".into(),
        detonation_fx_name: String::new(),
        detonation_ocl_name: String::new(),
        exhaust_name: "MissileExhaust".into(),
        secondary_damage: 0.0,
        secondary_damage_radius: 0.0,
        shock_wave_amount: 0.0,
        shock_wave_radius: 0.0,
        shock_wave_taper_off: 0.0,
        radius_damage_angle: std::f32::consts::PI,
        radius_damage_affects: generals_sim::weapon::WeaponAffectsMask::ENEMIES
            | generals_sim::weapon::WeaponAffectsMask::NEUTRALS,
        projectile_collides: crate::game_logic::weapon_bootstrap::PROJECTILE_COLLIDE_DEFAULT,
        scatter_radius: 0.0,
        scatter_table_offset: None,
        min_weapon_speed: 0.0,
        scale_weapon_speed: false,
        attack_range: 0.0,
        min_attack_range: 0.0,
        historic_weapon_key: String::new(),
        damage_status_type: None,
        historic_bonus_time_frames: 0,
        historic_bonus_count: 0,
        historic_bonus_radius: 0.0,
        historic_bonus_weapon: String::new(),
        die_on_detonate: false,
    });
    // Need a dummy target for drain to resolve? target_pos is Some so OK.
    drain_pending_projectiles(
        &mut combat,
        objects.read(),
        0,
        &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
    );
    let snaps: Vec<_> = combat.projectiles_snapshot();
    assert_eq!(snaps.len(), 1);
    assert_eq!(snaps[0].exhaust_name, "MissileExhaust");
    assert_eq!(snaps[0].source_team, Team::China);
    assert_eq!(
        snaps[0].source_veterancy,
        crate::game_logic::VeterancyLevel::Heroic
    );

    // There is intentionally no source object in `objects`: the queued
    // FireOCL must retain the fire-time transform rather than sampling a
    // deleted/re-owned object during the later combat drain.
    let fire_ocls = combat.take_fire_ocl();
    assert_eq!(fire_ocls.len(), 1);
    assert_eq!(fire_ocls[0].fire_fx_name, "FX_HeroicGenericTankGunNoTracer");
    assert_eq!(fire_ocls[0].target_id, Some(ObjectId(2)));
    assert_eq!(fire_ocls[0].target_position, Some(Vec3::new(10.0, 0.0, 0.0)));
    assert_eq!(fire_ocls[0].primary_damage_radius, 24.0);
    assert_eq!(fire_ocls[0].weapon_speed, 100.0 / 30.0);
    assert_eq!(fire_ocls[0].fire_ocl_name, "OCL_FireFieldSmall");
    assert_eq!(fire_ocls[0].source_team, Team::China);
    assert_eq!(
        fire_ocls[0].source_veterancy,
        crate::game_logic::VeterancyLevel::Heroic
    );
    assert!((fire_ocls[0].source_orientation - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
    assert_eq!(fire_ocls[0].source_velocity, Vec3::new(12.0, 0.0, -4.0));
}
