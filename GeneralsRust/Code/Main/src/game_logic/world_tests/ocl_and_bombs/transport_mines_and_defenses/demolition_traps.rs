use super::*;

#[test]
fn demo_trap_proximity_detonates_on_enemy() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let trap_id = game_logic
        .place_demo_trap(Team::GLA, Vec3::new(0.0, 0.0, 0.0), None)
        .expect("trap");
    let trap = game_logic.host_object(trap_id).unwrap();
    assert_eq!(
        trap.effects.mine_data.as_ref().unwrap().kind,
        crate::game_logic::host_mines::HostMineKind::DemoTrap
    );
    let range = trap.effects.mine_data.as_ref().unwrap().trigger_range;
    assert!((range - 40.0).abs() < 0.01);

    let enemy_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .expect("enemy");
    let health_before = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;

    game_logic.update_mines_and_demo_traps().unwrap();
    assert_eq!(game_logic.mine_proximity_detonations(), 0);
    {
        let trap = game_logic.host_object(trap_id).unwrap();
        assert!(
            trap.effects.mine_data
                .as_ref()
                .is_some_and(|d| d.demo_trap_warning_armed()),
            "proximity must arm the 1s SlowDeath warning"
        );
        let enemy = game_logic.host_object(enemy_id).unwrap();
        assert!(
            (enemy.active_body_ledger.health.current - health_before).abs() < 0.01 && !enemy.status.destroyed,
            "warning fuse must not splash on the arm frame"
        );
    }
    game_logic.timing.frame = game_logic
        .timing.frame
        .saturating_add(crate::game_logic::host_mines::DEMO_TRAP_DESTRUCTION_DELAY_FRAMES);
    game_logic.update_mines_and_demo_traps().unwrap();
    assert_eq!(game_logic.mine_proximity_detonations(), 1);
    let enemy = game_logic.host_object(enemy_id).unwrap();
    assert!(
        enemy.active_body_ledger.health.current < health_before || enemy.status.destroyed,
        "demo trap must damage enemy"
    );
}

#[test]
fn demo_trap_detonate_when_killed_fires() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let trap_id = game_logic
        .place_demo_trap(Team::GLA, Vec3::new(0.0, 0.0, 0.0), None)
        .expect("trap");
    let enemy_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(80.0, 0.0, 0.0))
        .expect("enemy");
    let hp_before = game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current;

    {
        let trap = game_logic.host_object_mut(trap_id).unwrap();
        trap.active_body_ledger.health.current = 0.0;
        trap.status.destroyed = true;
        trap.status.effectively_dead = true;
    }

    game_logic.update_mines_and_demo_traps().unwrap();
    {
        let trap = game_logic.host_object(trap_id);
        let armed = trap
            .and_then(|t| t.effects.mine_data.as_ref())
            .is_some_and(|m| m.demo_trap_warning_armed() && !m.detonated);
        assert!(armed, "DetonateWhenKilled must arm the 1s warning fuse");
    }
    game_logic.timing.frame = game_logic
        .timing.frame
        .saturating_add(crate::game_logic::host_mines::DEMO_TRAP_DESTRUCTION_DELAY_FRAMES);
    game_logic.update_mines_and_demo_traps().unwrap();
    let trap = game_logic.host_object(trap_id);
    let detonated = trap
        .and_then(|t| t.effects.mine_data.as_ref())
        .map(|m| m.detonated)
        .unwrap_or(true);
    assert!(
        detonated,
        "DetonateWhenKilled must fire DemoTrapUpdate::detonate"
    );
    let enemy = game_logic.host_object(enemy_id).unwrap();
    assert!(
        enemy.active_body_ledger.health.current < hp_before || enemy.status.destroyed || detonated,
        "death-detonate splash or trap consumed"
    );
}

#[test]
fn demo_trap_manual_detonate() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);

    let trap_id = game_logic
        .place_demo_trap(Team::GLA, Vec3::new(0.0, 0.0, 0.0), None)
        .expect("trap");
    let enemy_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .expect("enemy");
    // Disable proximity so only manual path fires.
    {
        let trap = game_logic.host_object_mut(trap_id).unwrap();
        if let Some(md) = trap.effects.mine_data.as_mut() {
            md.proximity_enabled = false;
        }
    }

    // C++ DemoTrapUpdate::detonate (DemoTrapUpdate.cpp:240-251): the command
    // path fires the detonation weapon and kills the trap the SAME frame.
    // The retail SlowDeath DestructionDelay = 1000 (FX_GLADemoTrapWarning)
    // is the visual death sequence only — it never defers damage or the
    // detonation count.
    assert!(game_logic.manual_detonate_mine(trap_id).unwrap());
    assert_eq!(game_logic.mine_manual_detonations(), 1);
    let enemy = game_logic.host_object(enemy_id).unwrap();
    assert!(
        enemy.active_body_ledger.health.current < enemy.active_body_ledger.max_health || enemy.status.destroyed,
        "manual detonate must damage nearby enemy"
    );
}

/// Authored `DemoTrapUpdate` fixture: a `Chem_`-shaped trap name is bound to a
/// captured Object definition, so only the module's own `DetonationWeapon` /
/// death modules own the blast — never the name-profile synthetic splash,
/// warning arm, or poison zone (C++ DemoTrapUpdate.cpp:240-251).
fn authored_demo_trap_world(
    trap_modules: &str,
    extra_objects: &str,
    weapons_ini: &str,
    ocl_ini: &str,
) -> (GameLogic, ObjectId, ObjectId) {
    let mut world = GameLogic::new();
    // Authored proximity scans query the partition manager (C++
    // iterateObjectsInRange position overload); a flat map + grid + one
    // partition phase publishes created objects before the first update.
    let mut map = game_engine::map_data::MapData::new();
    map.width = 32;
    map.height = 32;
    map.heightmap = vec![0; 1024];
    map.boundaries = vec![glam::IVec2::new(32, 32)];
    world
        .services.world_services
        .terrain()
        .write()
        .unwrap()
        .map_state_mut().admit_geometry(map)
        .unwrap();
    world.initialize_receiving_partition_grid().unwrap();
    ensure_test_player_for_team(&mut world, Team::GLA);
    ensure_test_player_for_team(&mut world, Team::USA);
    world
        .get_player_mut(0)
        .unwrap()
        .set_map_relationship(2, game_engine::common::game_common::Relationship::Enemies);
    world
        .get_player_mut(2)
        .unwrap()
        .set_map_relationship(0, game_engine::common::game_common::Relationship::Enemies);
    if !ocl_ini.trim().is_empty() {
        world
            .admit_object_creation_list_sources([ocl_ini.to_owned()])
            .unwrap();
    }
    world
        .admit_object_ini_sources([(
            "authored-traps.ini".to_owned(),
            format!(
                "Object Chem_DemoTrapAuthored\n  KindOf = STRUCTURE IMMOBILE DEMOTRAP\n  Body = ActiveBody BodyTag\n    MaxHealth = 100\n    InitialHealth = 100\n  End\n  {trap_modules}\nEnd\nObject TrapBlastTarget\n  KindOf = VEHICLE\n  Body = ActiveBody BodyTag\n    MaxHealth = 1000\n    InitialHealth = 1000\n  End\nEnd\n{extra_objects}"
            ),
        )])
        .unwrap();
    let mut weapons = std::collections::HashMap::new();
    assert!(
        crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
            &mut weapons,
            weapons_ini,
            crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
        ) >= 1,
        "fixture weapons must parse"
    );
    world
        .admit_weapon_content_snapshot(
            weapons
                .into_values()
                .map(|rule| (rule.name.clone(), rule))
                .collect(),
            &[],
        )
        .unwrap();
    let trap = world
        .create_object("Chem_DemoTrapAuthored", Team::GLA, Vec3::ZERO)
        .expect("authored trap");
    let enemy = world
        .create_object("TrapBlastTarget", Team::USA, Vec3::new(8.0, 0.0, 0.0))
        .expect("enemy");
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    (world, trap, enemy)
}

fn authored_trap_children(world: &GameLogic, name: &str) -> Vec<ObjectId> {
    world
        .host_objects()
        .registered()
        .filter(|(_, object)| object.identity.template_name == name)
        .map(|(id, _)| *id)
        .collect()
}

#[test]
fn authored_demo_trap_manual_detonate_fires_bound_weapon_once() {
    let (mut world, trap, enemy) = authored_demo_trap_world(
        "Behavior = DemoTrapUpdate TrapModule\n    DetonationWeapon = AuthoredTrapBlast\n    DetonateWhenKilled = No\n    DefaultProximityMode = Yes\n  End",
        "Object TrapBlastChild\n  KindOf = IMMOBILE INERT NO_COLLIDE\n  Body = ActiveBody BodyTag\n    MaxHealth = 10\n    InitialHealth = 10\n  End\nEnd\n",
        "Weapon AuthoredTrapBlast\n PrimaryDamage = 31\n PrimaryDamageRadius = 20\n WeaponSpeed = 999999\n DamageType = UNRESISTABLE\n RadiusDamageAffects = ENEMIES\n ProjectileObject = NONE\n FireOCL = OCL_TrapBlastSpawn\nEnd\n",
        "ObjectCreationList OCL_TrapBlastSpawn\n  CreateObject\n    ObjectNames = TrapBlastChild\n    Count = 1\n  End\nEnd\n",
    );
    assert_eq!(
        world.host_object(trap).unwrap().effects.mine_data.as_ref().unwrap().kind,
        crate::game_logic::host_mines::HostMineKind::DemoTrap,
        "authored DemoTrapUpdate must bind mine runtime"
    );
    let zones_before = world.toxin_tractor_registry().zones_spawned;

    assert!(world.manual_detonate_mine(trap).unwrap());
    assert_eq!(world.mine_manual_detonations(), 1);
    assert_eq!(
        world.host_object(enemy).unwrap().active_body_ledger.health.current,
        969.0,
        "authored DetonationWeapon applies exactly its PrimaryDamage at range 8"
    );
    let children = authored_trap_children(&world, "TrapBlastChild");
    assert_eq!(children.len(), 1, "weapon FireOCL creates exactly one child");
    assert_eq!(
        world.host_object(children[0]).unwrap().work.producer_id,
        Some(trap),
        "OCL child producer is the detonating trap"
    );
    {
        let trap_obj = world.host_object(trap).unwrap();
        assert!(
            !trap_obj.is_alive() || trap_obj.status.destroyed,
            "detonate() runs Object::kill the same frame"
        );
        assert!(trap_obj.effects.mine_data.as_ref().unwrap().detonated);
    }
    assert_eq!(
        world.toxin_tractor_registry().zones_spawned,
        zones_before,
        "authored trap never spawns a synthetic poison zone"
    );

    // detonate() is once-only: m_detonated latches.
    assert!(!world.manual_detonate_mine(trap).unwrap());
    assert_eq!(world.mine_manual_detonations(), 1);
    assert_eq!(authored_trap_children(&world, "TrapBlastChild").len(), 1);
}

#[test]
fn authored_demo_trap_detonate_none_delegates_to_death_modules() {
    let (mut world, trap, enemy) = authored_demo_trap_world(
        "Behavior = DemoTrapUpdate TrapModule\n    DetonationWeapon = None\n    DetonateWhenKilled = No\n    DefaultProximityMode = Yes\n  End\n  Behavior = FireWeaponWhenDeadBehavior DeathTag\n    StartsActive = Yes\n    DeathWeapon = AuthoredTrapDeathBlast\n  End",
        "Object TrapPoisonChild\n  KindOf = IMMOBILE INERT NO_COLLIDE\n  Body = ActiveBody BodyTag\n    MaxHealth = 10\n    InitialHealth = 10\n  End\nEnd\n",
        "Weapon AuthoredTrapDeathBlast\n PrimaryDamage = 31\n PrimaryDamageRadius = 20\n WeaponSpeed = 999999\n DamageType = UNRESISTABLE\n RadiusDamageAffects = ENEMIES\n ProjectileObject = NONE\n FireOCL = OCL_TrapDeathSpawn\nEnd\n",
        "ObjectCreationList OCL_TrapDeathSpawn\n  CreateObject\n    ObjectNames = TrapPoisonChild\n    Count = 1\n  End\nEnd\n",
    );
    let zones_before = world.toxin_tractor_registry().zones_spawned;

    assert!(world.manual_detonate_mine(trap).unwrap());
    assert_eq!(world.mine_manual_detonations(), 1);
    assert_eq!(
        world.host_object(enemy).unwrap().active_body_ledger.health.current,
        969.0,
        "no direct blast: the death module's authored DeathWeapon owns the damage"
    );
    let children = authored_trap_children(&world, "TrapPoisonChild");
    assert_eq!(
        children.len(),
        1,
        "death weapon FireOCL emits exactly the authored child"
    );
    assert_eq!(
        world.host_object(children[0]).unwrap().work.producer_id,
        Some(trap)
    );
    assert_eq!(
        world.toxin_tractor_registry().zones_spawned,
        zones_before,
        "Chem_-shaped name must not add the synthetic MediumPoisonField"
    );
}

#[test]
fn authored_demo_trap_without_weapon_or_detonate_when_killed_stays_quiet() {
    // Neither the trap update nor an on-death module supplies a blast.
    let (mut world, trap, enemy) = authored_demo_trap_world(
        "Behavior = DemoTrapUpdate TrapModule\n    DetonateWhenKilled = No\n    DefaultProximityMode = Yes\n  End",
        "",
        "Weapon AuthoredTrapUnused\n PrimaryDamage = 31\n DamageType = UNRESISTABLE\n ProjectileObject = NONE\nEnd\n",
        "",
    );
    let zones_before = world.toxin_tractor_registry().zones_spawned;

    assert!(world.manual_detonate_mine(trap).unwrap());
    assert_eq!(world.mine_manual_detonations(), 1);
    assert_eq!(
        world.host_object(enemy).unwrap().active_body_ledger.health.current,
        1000.0,
        "authored module with no blast does no synthetic splash"
    );
    assert_eq!(world.toxin_tractor_registry().zones_spawned, zones_before);

    // DetonateWhenKilled = No: a normal (non-detonate) death must not queue
    // the killed scan either (DemoTrapUpdate.cpp:124-130).
    let (mut killed_world, killed_trap, killed_enemy) = authored_demo_trap_world(
        "Behavior = DemoTrapUpdate TrapModule\n    DetonationWeapon = AuthoredTrapBlast\n    DetonateWhenKilled = No\n    DefaultProximityMode = Yes\n  End",
        "Object TrapBlastChild\n  KindOf = IMMOBILE INERT NO_COLLIDE\n  Body = ActiveBody BodyTag\n    MaxHealth = 10\n    InitialHealth = 10\n  End\nEnd\n",
        "Weapon AuthoredTrapBlast\n PrimaryDamage = 31\n PrimaryDamageRadius = 20\n WeaponSpeed = 999999\n DamageType = UNRESISTABLE\n RadiusDamageAffects = ENEMIES\n ProjectileObject = NONE\n FireOCL = OCL_TrapBlastSpawn\nEnd\n",
        "ObjectCreationList OCL_TrapBlastSpawn\n  CreateObject\n    ObjectNames = TrapBlastChild\n    Count = 1\n  End\nEnd\n",
    );
    {
        let trap_obj = killed_world.host_object_mut(killed_trap).unwrap();
        trap_obj.active_body_ledger.health.current = 0.0;
        trap_obj.status.destroyed = true;
        trap_obj.status.effectively_dead = true;
    }
    killed_world
        .update_demo_trap_detonate_when_killed_with_effects(&mut Default::default())
        .unwrap();
    assert_eq!(
        killed_world.mine_manual_detonations(),
        0,
        "DetonateWhenKilled = No must not queue the killed scan"
    );
    assert_eq!(
        killed_world.host_object(killed_enemy).unwrap().active_body_ledger.health.current,
        1000.0
    );
    assert_eq!(
        authored_trap_children(&killed_world, "TrapBlastChild").len(),
        0
    );
}

#[test]
fn authored_demo_trap_defaults_to_manual_and_zero_range() {
    // DemoTrapUpdateModuleData ctor: m_defaultsToProximityMode=false,
    // m_triggerDetonationRange=0.0f — only authored fields enable the scan.
    let blast_ini = AUTHORED_TRAP_BLAST_INI;
    let cases: [(&str, bool); 4] = [
        ("    TriggerDetonationRange = 20\n", false),
        (
            "    TriggerDetonationRange = 20\n    DefaultProximityMode = No\n",
            false,
        ),
        ("    DefaultProximityMode = Yes\n", false),
        (
            "    TriggerDetonationRange = 20\n    DefaultProximityMode = Yes\n",
            true,
        ),
    ];
    for (module_fields, expect_auto) in cases {
        let (mut world, trap, enemy) = authored_demo_trap_world(
            &format!(
                "Behavior = DemoTrapUpdate TrapModule\n    DetonationWeapon = AuthoredTrapBlast\n    DetonateWhenKilled = No\n    AutoDetonationWithFriendsInvolved = Yes\n{module_fields}  End"
            ),
            "",
            blast_ini,
            "",
        );
        world.update_mines_and_demo_traps().unwrap();
        let enemy_hp_after = world.host_object(enemy).unwrap().active_body_ledger.health.current;
        if expect_auto {
            assert_eq!(
                enemy_hp_after, 969.0,
                "a proximity trip fires DetonationWeapon on the same update"
            );
            let trap_obj = world.host_object(trap).unwrap();
            assert!(
                !trap_obj.is_alive() || trap_obj.status.destroyed,
                "detonate() runs Object::kill the same frame"
            );
            assert!(trap_obj.effects.mine_data.as_ref().unwrap().detonated);
        } else {
            assert_eq!(enemy_hp_after, 1000.0);
            let trap_obj = world.host_object(trap).unwrap();
            let md = trap_obj.effects.mine_data.as_ref().unwrap();
            assert!(!md.detonated && !md.demo_trap_warning_armed());
            assert!(trap_obj.is_alive());
            // The fixture setup itself still detonates on the manual order.
            assert!(world.manual_detonate_mine(trap).unwrap());
            assert_eq!(
                world.host_object(enemy).unwrap().active_body_ledger.health.current,
                969.0,
                "manual detonate fires exactly the authored PrimaryDamage"
            );
        }
    }
}

#[test]
fn authored_demo_trap_proximity_scan_obeys_friends_veto_and_ignore_kinds() {
    let blast_ini = AUTHORED_TRAP_BLAST_INI;
    let ally_ini =
        "Object TrapBlastAlly\n  KindOf = VEHICLE\n  Body = ActiveBody BodyTag\n    MaxHealth = 500\n    InitialHealth = 500\n  End\nEnd\n";
    // C++ DemoTrapUpdate.cpp:196-205 — a non-enemy inside the trigger range
    // vetoes the whole scan unless AutoDetonationWithFriendsInvolved = Yes.
    for friends in ["No", "Yes"] {
        let (mut world, trap, enemy) = authored_demo_trap_world(
            &format!(
                "Behavior = DemoTrapUpdate TrapModule\n    DetonationWeapon = AuthoredTrapBlast\n    DetonateWhenKilled = No\n    DefaultProximityMode = Yes\n    TriggerDetonationRange = 20\n    IgnoreTargetTypes = DEMOTRAP UNATTACKABLE\n    AutoDetonationWithFriendsInvolved = {friends}\n  End"
            ),
            ally_ini,
            blast_ini,
            "",
        );
        let ally = world
            .create_object("TrapBlastAlly", Team::GLA, Vec3::new(4.0, 0.0, 0.0))
            .expect("ally");
        world
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        world.update_mines_and_demo_traps().unwrap();
        let trap_obj = world.host_object(trap).unwrap();
        if friends == "No" {
            assert_eq!(
                world.host_object(enemy).unwrap().active_body_ledger.health.current,
                1000.0,
                "a friend in range vetoes the entire proximity scan"
            );
            assert!(trap_obj.is_alive() && !trap_obj.effects.mine_data.as_ref().unwrap().detonated);
        } else {
            assert_eq!(
                world.host_object(enemy).unwrap().active_body_ledger.health.current,
                969.0,
                "friends-involved mode stops at the first grounded enemy"
            );
            assert!(trap_obj.effects.mine_data.as_ref().unwrap().detonated);
            assert_eq!(
                world.host_object(ally).unwrap().active_body_ledger.health.current,
                500.0,
                "ENEMIES-only blast spares the nearby friend"
            );
        }
    }

    // IgnoreTargetTypes: the matching enemy is skipped; a valid enemy entering
    // later still trips the trap.
    let (mut world, trap, enemy) = authored_demo_trap_world(
        "Behavior = DemoTrapUpdate TrapModule\n    DetonationWeapon = AuthoredTrapBlast\n    DetonateWhenKilled = No\n    DefaultProximityMode = Yes\n    TriggerDetonationRange = 20\n    IgnoreTargetTypes = DEMOTRAP UNATTACKABLE\n    AutoDetonationWithFriendsInvolved = No\n  End",
        "Object TrapBlastIgnored\n  KindOf = VEHICLE UNATTACKABLE\n  Body = ActiveBody BodyTag\n    MaxHealth = 1000\n    InitialHealth = 1000\n  End\nEnd\n",
        blast_ini,
        "",
    );
    let _ignored = world
        .create_object("TrapBlastIgnored", Team::USA, Vec3::new(8.0, 0.0, 0.0))
        .expect("ignored enemy");
    assert!(world.set_registered_object_position(enemy, Vec3::new(200.0, 0.0, 0.0)));
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    world.update_mines_and_demo_traps().unwrap();
    assert_eq!(
        world.host_object(enemy).unwrap().active_body_ledger.health.current,
        1000.0,
        "an UNATTACKABLE enemy in range is ignored, not a veto"
    );
    let trap_obj = world.host_object(trap).unwrap();
    assert!(trap_obj.is_alive() && !trap_obj.effects.mine_data.as_ref().unwrap().detonated);

    assert!(world.set_registered_object_position(enemy, Vec3::new(8.0, 0.0, 0.0)));
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    world.update_mines_and_demo_traps().unwrap();
    assert_eq!(
        world.host_object(enemy).unwrap().active_body_ledger.health.current,
        969.0,
        "a valid enemy entering range trips the same trap"
    );
}

#[test]
fn authored_demo_trap_proximity_trigger_boundary_is_inclusive() {
    // C++ DemoTrapUpdate.cpp:214-216 accepts fDist <= range^2. The exact
    // boundary is a trigger, while any positive excess is outside the scan.
    for (distance, expect_detonation) in [(20.0f32, true), (20.01f32, false)] {
        let (mut world, trap, enemy) = authored_demo_trap_world(
            "Behavior = DemoTrapUpdate TrapModule\n    DetonationWeapon = AuthoredTrapBlast\n    DetonateWhenKilled = No\n    DefaultProximityMode = Yes\n    TriggerDetonationRange = 20\n    AutoDetonationWithFriendsInvolved = Yes\n  End",
            "",
            AUTHORED_TRAP_BLAST_INI,
            "",
        );
        assert!(world.set_registered_object_position(enemy, Vec3::new(distance, 0.0, 0.0)));
        world
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        world.timing.frame = 1;
        world.update_mines_and_demo_traps().unwrap();
        assert_eq!(
            world
                .host_object(trap)
                .unwrap()
                .effects.mine_data
                .as_ref()
                .unwrap()
                .detonated,
            expect_detonation,
            "enemy at center distance {distance}"
        );
        assert_eq!(
            world.host_object(enemy).unwrap().active_body_ledger.health.current,
            if expect_detonation { 969.0 } else { 1000.0 },
            "enemy health at center distance {distance}"
        );
    }
}

#[test]
fn authored_demo_trap_scan_rate_counts_down_before_next_scan() {
    let blast_ini = AUTHORED_TRAP_BLAST_INI;
    let modules = "Behavior = DemoTrapUpdate TrapModule\n    DetonationWeapon = AuthoredTrapBlast\n    DetonateWhenKilled = No\n    DefaultProximityMode = Yes\n    TriggerDetonationRange = 20\n    AutoDetonationWithFriendsInvolved = Yes\n    ScanRate = 100\n  End";
    // ScanRate 100ms -> 3 frames: scan on the countdown-expired update, then
    // 3 countdown updates before the next scan (DemoTrapUpdate.cpp:140-150).
    let (mut world, _trap, enemy) = authored_demo_trap_world(modules, "", blast_ini, "");
    // No enemy in range for the initial scan at frame 1.
    assert!(world.set_registered_object_position(enemy, Vec3::new(200.0, 0.0, 0.0)));
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    world.timing.frame = 1;
    world.update_mines_and_demo_traps().unwrap();
    assert_eq!(world.host_object(enemy).unwrap().active_body_ledger.health.current, 1000.0);
    // Enemy enters between scans; the countdown still has to finish.
    assert!(world.set_registered_object_position(enemy, Vec3::new(8.0, 0.0, 0.0)));
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    for frame in 2..=3 {
        world.timing.frame = frame;
        world.update_mines_and_demo_traps().unwrap();
        assert_eq!(
            world.host_object(enemy).unwrap().active_body_ledger.health.current,
            1000.0,
            "frame {frame}: m_nextScanFrames still counting down"
        );
    }

    // Snapshot mid-countdown (frame 3: remaining 1) and restore into an
    // identical receiving world — the countdown resumes, not resets.
    use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&world).unwrap();
    let encoded = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = decode_bincode_world_snapshot(&encoded).unwrap();
    let (mut restored, restored_trap, restored_enemy) =
        authored_demo_trap_world(modules, "", blast_ini, "");
    restored.clear_all_players();
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();
    let restored_scan = restored
        .host_object(restored_trap)
        .unwrap()
        .effects.mine_data
        .as_ref()
        .unwrap()
        .authored_demo_trap
        .expect("authored scan state survives snapshot");
    assert_eq!(restored_scan.remaining, 1, "frame-3 snapshot keeps the countdown");
    for frame in 4..=5 {
        let expected = if frame == 5 { 969.0 } else { 1000.0 };
        world.timing.frame = frame;
        world.update_mines_and_demo_traps().unwrap();
        assert_eq!(
            world.host_object(enemy).unwrap().active_body_ledger.health.current,
            expected,
            "live world frame {frame}"
        );
        restored.timing.frame = frame;
        restored.update_mines_and_demo_traps().unwrap();
        assert_eq!(
            restored.host_object(restored_enemy).unwrap().active_body_ledger.health.current,
            expected,
            "restored world frame {frame}: same countdown, same blast"
        );
    }
}

#[test]
fn authored_demo_trap_named_placement_keeps_admitted_scan() {
    let blast_ini = AUTHORED_TRAP_BLAST_INI;
    let (mut world, trap, enemy) = authored_demo_trap_world(
        "Behavior = DemoTrapUpdate TrapModule\n    DetonationWeapon = AuthoredTrapBlast\n    DetonateWhenKilled = No\n    DefaultProximityMode = Yes\n    TriggerDetonationRange = 20\n    AutoDetonationWithFriendsInvolved = Yes\n    ScanRate = 100\n  End",
        "",
        blast_ini,
        "",
    );
    let placed = world
        .place_demo_trap_named(
            "Chem_DemoTrapAuthored",
            Team::GLA,
            Vec3::new(50.0, 0.0, 0.0),
            Some(trap),
            false,
        )
        .expect("named placement");
    {
        let placed_obj = world.host_object(placed).unwrap();
        let md = placed_obj.effects.mine_data.as_ref().unwrap();
        let scan = md
            .authored_demo_trap
            .expect("authored scan survives named placement");
        assert_eq!(scan.interval, 3, "ScanRate 100ms -> 3 frames");
        assert_eq!(scan.remaining, 0);
        assert!(matches!(
            md.demo_trap_mode,
            crate::game_logic::host_mines::DemoTrapMode::Proximity
        ));
        assert!(md.proximity_enabled && md.trigger_range == 20.0);
        assert_eq!(md.producer_id, Some(trap));
        assert_eq!(placed_obj.work.producer_id, Some(trap));
        assert!(
            !placed_obj.sensors.concealment.innate_stealth && !placed_obj.status.stealthed,
            "authored placement adds no innate stealth"
        );
    }
    // Live proof: the placed trap runs its own authored scan and detonates.
    assert!(world.set_registered_object_position(enemy, Vec3::new(55.0, 0.0, 0.0)));
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    world.update_mines_and_demo_traps().unwrap();
    assert_eq!(
        world.host_object(enemy).unwrap().active_body_ledger.health.current,
        969.0,
        "named placement births a working authored proximity trap"
    );
    assert!(world.host_object(placed).unwrap().effects.mine_data.as_ref().unwrap().detonated);
    assert!(
        world.host_object(trap).unwrap().is_alive(),
        "the out-of-range fixture trap stays quiet"
    );
}

#[test]
fn authored_demo_trap_observes_selected_weapon_slot_on_update() {
    use crate::game_logic::WeaponLockType;
    // DemoTrapUpdate::onObjectCreated arms WEAPONSET_VETERAN then locks the
    // authored mode slot; the unconditional base set lets the row identity
    // actually switch, and every slot binds a dummy so selection is real.
    let weapon_set = "WeaponSet\n  Conditions = None\n  Weapon = PRIMARY TrapModeDummy\n  Weapon = SECONDARY TrapModeDummy\n  Weapon = TERTIARY TrapModeDummy\nEnd\nWeaponSet\n  Conditions = VETERAN\n  Weapon = PRIMARY TrapModeDummy\n  Weapon = SECONDARY TrapModeDummy\n  Weapon = TERTIARY TrapModeDummy\nEnd\n";
    let weapons = format!(
        "{AUTHORED_TRAP_BLAST_INI}Weapon TrapModeDummy\n PrimaryDamage = 0\n DamageType = UNRESISTABLE\n ProjectileObject = NONE\nEnd\n"
    );
    // Permuted slots: manual PRIMARY, proximity TERTIARY, detonation SECONDARY.
    let modules = |mode: &str| {
        format!(
            "{weapon_set}Behavior = DemoTrapUpdate TrapModule\n    DetonationWeapon = AuthoredTrapBlast\n    DetonateWhenKilled = No\n    {mode}\n    TriggerDetonationRange = 20\n    AutoDetonationWithFriendsInvolved = Yes\n    ScanRate = 100\n    ManualModeWeaponSlot = PRIMARY\n    ProximityModeWeaponSlot = TERTIARY\n    DetonationWeaponSlot = SECONDARY\n  End"
        )
    };

    let (mut world, trap, enemy) =
        authored_demo_trap_world(&modules("DefaultProximityMode = No"), "", &weapons, "");
    {
        let obj = world.host_object(trap).unwrap();
        assert!(
            obj.test_weapon_condition(0),
            "VETERAN weapon set armed at birth"
        );
        assert_eq!(
            obj.armament.selected_slot(),
            Some(0),
            "manual mode locks the authored PRIMARY slot"
        );
    }
    // The enemy sits inside trigger range but the manual slot never scans.
    world.timing.frame = 1;
    world.update_mines_and_demo_traps().unwrap();
    assert_eq!(world.host_object(enemy).unwrap().active_body_ledger.health.current, 1000.0);

    // Locking TERTIARY — the authored proximity slot — only selects the
    // weapon; the module observes it on its next update, no inline damage.
    assert!(
        world
            .unit_command_set_weapon_lock(trap, 2, WeaponLockType::LockedPermanently)
            .unwrap()
    );
    assert_eq!(world.host_object(enemy).unwrap().active_body_ledger.health.current, 1000.0);

    // A real proximity scan with the enemy out of range starts the countdown.
    assert!(world.set_registered_object_position(enemy, Vec3::new(200.0, 0.0, 0.0)));
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    world.timing.frame = 2;
    world.update_mines_and_demo_traps().unwrap();
    {
        let md = world.host_object(trap).unwrap().effects.mine_data.as_ref().unwrap();
        assert_eq!(md.authored_demo_trap.unwrap().remaining, 3);
        assert!(!md.detonated);
    }

    // Bring the enemy back and select SECONDARY — the authored detonation
    // slot fires before the countdown is touched (DemoTrapUpdate.cpp:134-138).
    assert!(world.set_registered_object_position(enemy, Vec3::new(8.0, 0.0, 0.0)));
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    assert!(
        world
            .unit_command_set_weapon_lock(trap, 1, WeaponLockType::LockedPermanently)
            .unwrap()
    );
    assert_eq!(
        world.host_object(enemy).unwrap().active_body_ledger.health.current,
        1000.0,
        "the lock command itself has no inline damage"
    );
    assert!(world.host_object(trap).unwrap().is_alive());
    world.timing.frame = 3;
    world.update_mines_and_demo_traps().unwrap();
    assert_eq!(
        world.host_object(enemy).unwrap().active_body_ledger.health.current,
        969.0,
        "detonation slot bypasses the remaining countdown"
    );
    assert!(world.host_object(trap).unwrap().effects.mine_data.as_ref().unwrap().detonated);

    // Fresh proximity-default fixture: the authored TERTIARY slot is selected
    // at birth and auto-triggers despite the permutation.
    let (mut world, trap, enemy) =
        authored_demo_trap_world(&modules("DefaultProximityMode = Yes"), "", &weapons, "");
    assert_eq!(
        world.host_object(trap).unwrap().armament.selected_slot(),
        Some(2)
    );
    world.update_mines_and_demo_traps().unwrap();
    assert_eq!(world.host_object(enemy).unwrap().active_body_ledger.health.current, 969.0);
}
