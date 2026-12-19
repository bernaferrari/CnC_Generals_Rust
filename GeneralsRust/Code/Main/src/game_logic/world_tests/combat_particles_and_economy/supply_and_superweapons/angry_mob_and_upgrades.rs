use super::*;

#[test]
fn angry_mob_projectile_flies_and_impacts() {
    use crate::game_logic::host_angry_mob::{
        ANGRY_MOB_MOLOTOV_DAMAGE, ANGRY_MOB_MOLOTOV_PROJECTILE, ANGRY_MOB_ROCK_DAMAGE,
        ANGRY_MOB_ROCK_PROJECTILE, AngryMobProjectileKind, angry_mob_projectile_flight_frames,
    };

    let mut logic = GameLogic::new();
    let mut nexus_tpl = ThingTemplate::new("GLAInfantryAngryMobNexus");
    nexus_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(500.0);
    logic
        .templates
        .insert("GLAInfantryAngryMobNexus".to_string(), nexus_tpl);

    let mut enemy_tpl = ThingTemplate::new("TestInfantry");
    enemy_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(200.0);
    logic
        .templates
        .insert("TestInfantry".to_string(), enemy_tpl);

    let nexus = logic
        .create_object(
            "GLAInfantryAngryMobNexus",
            Team::GLA,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("nexus");
    let enemy = logic
        .create_object("TestInfantry", Team::USA, Vec3::new(80.0, 0.0, 0.0))
        .expect("enemy");
    let hp_before = logic
        .host_object(enemy)
        .map(|e| e.health.current)
        .unwrap_or(0.0);

    let from = Vec3::new(0.0, 2.0, 0.0);
    let aim = Vec3::new(80.0, 0.0, 0.0);
    let mid = logic
        .spawn_angry_mob_projectile(
            nexus,
            from,
            aim,
            Some(enemy),
            AngryMobProjectileKind::Molotov,
        )
        .expect("spawn molotov");
    assert!(logic.angry_mob_projectiles_spawned >= 1);
    assert_eq!(
        logic.host_object(mid).map(|o| o.template_name.as_str()),
        Some(ANGRY_MOB_MOLOTOV_PROJECTILE)
    );

    use crate::save_load::snapshot::{SnapshotBuilder, decode_bincode_world_snapshot};
    logic.frame += 1;
    logic.update_angry_mob_projectiles().unwrap();
    let snapshot = SnapshotBuilder::new().create_world_snapshot(&logic).unwrap();
    let encoded = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = decode_bincode_world_snapshot(&encoded).unwrap();
    let mut restored = GameLogic::new();
    restored.templates = logic.templates.clone();
    SnapshotBuilder::new()
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();
    assert_eq!(restored.objects.angry_mob_flight(mid), logic.objects.angry_mob_flight(mid));
    assert_eq!(restored.frame, logic.frame);

    let max_steps =
        angry_mob_projectile_flight_frames(from, aim, AngryMobProjectileKind::Molotov).max(5);
    for _ in 0..max_steps {
        for world in [&mut logic, &mut restored] {
            world.frame = world.frame.saturating_add(1);
            world.update_angry_mob_projectiles().unwrap();
        }
        assert_eq!(
            restored.host_object(mid).map(|object| object.get_position()),
            logic.host_object(mid).map(|object| object.get_position()),
        );
        if !logic
            .objects
            .registered()
            .any(|(id, object)| object.is_alive() && logic.objects.angry_mob_flight(*id).is_some())
        {
            break;
        }
    }
    logic.process_destroy_list();
    restored.process_destroy_list();
    assert!(restored.objects.angry_mob_flight(mid).is_none());

    let hp_after = logic
        .host_object(enemy)
        .map(|e| e.health.current)
        .unwrap_or(0.0);
    assert_eq!(restored.host_object(enemy).unwrap().health.current, hp_after);
    assert!(
        hp_after < hp_before - 0.5,
        "molotov impact should damage enemy {hp_before} -> {hp_after} (base {ANGRY_MOB_MOLOTOV_DAMAGE})"
    );
    assert!(
        !logic
            .objects
            .registered()
            .any(|(id, object)| object.is_alive() && logic.objects.angry_mob_flight(*id).is_some()),
        "projectile should detonate"
    );
    let _ = (ANGRY_MOB_ROCK_DAMAGE, ANGRY_MOB_ROCK_PROJECTILE);
}

/// One original frame of the nexus' authored module order: SpawnBehavior and
/// QueueProductionExitUpdate each count update visits, so both must be driven
/// every frame (C++ visits them in module order).
fn tick_nexus_spawn_modules(logic: &mut GameLogic, nid: ObjectId) {
    let parent = logic.host_object(nid).unwrap();
    let metadata = parent.get_template().production_exit_metadata.unwrap();
    let before_spawn = parent.get_template().queue_exit_precedes_spawn_behavior();
    if before_spawn {
        logic.objects.get_mut(&nid).unwrap().tick_queue_exit(&metadata);
    }
    logic
        .update_spawn_behavior_with_effects(&mut Default::default())
        .unwrap();
    if !before_spawn {
        logic.objects.get_mut(&nid).unwrap().tick_queue_exit(&metadata);
    }
}

#[test]
fn angry_mob_damages_nearby_enemies_over_frames() {
    use crate::game_logic::host_angry_mob::{
        ANGRY_MOB_ATTACK_RANGE, ANGRY_MOB_EXPAND_INTERVAL_FRAMES, ANGRY_MOB_INITIAL_MEMBERS,
        ANGRY_MOB_MAX_MEMBERS, ANGRY_MOB_RESIDUAL_WEAPON, ANGRY_MOB_TICK_INTERVAL_FRAMES,
        UPGRADE_GLA_ARM_THE_MOB, angry_mob_damage_for_tick, is_angry_mob_nexus_template,
    };
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;

    ensure_host_weapon_store();

    let mut game_logic = GameLogic::new();
    let mut player = Player::new(1, Team::GLA, "GLA", true);
    player.resources.supplies = 10_000;
    game_logic.add_player(player);

    // The enemies are Objects of the same admitted content as the mob
    // (ThingFactory definitions load before any Object exists).
    let source = "Object TestTank\nKindOf = VEHICLE SELECTABLE SCORE\nTransportSlotCount = 3\nBuildCost = 600\nBody = ActiveBody Body\nMaxHealth = 250\nInitialHealth = 250\nEnd\nEnd\nObject GLAInfantryAngryMobNexus\nKindOf = INFANTRY SELECTABLE\nBody = ImmortalBody NexusBody\nMaxHealth = 99999\nInitialHealth = 99999\nEnd\nBehavior = AIUpdateInterface NexusAI\nEnd\nBehavior = SpawnBehavior Spawn\nSpawnNumber = 10\nSpawnReplaceDelay = 30000\nSpawnTemplateName = CombatMobMember\nInitialBurst = 5\nAggregateHealth = Yes\nExitByBudding = Yes\nEnd\nBehavior = QueueProductionExitUpdate Exit\nUnitCreatePoint = X:0 Y:0 Z:0\nNaturalRallyPoint = X:0 Y:0 Z:0\nExitDelay = 5000\nInitialBurst = 5\nEnd\nEnd\nObject CombatMobMember\nKindOf = INFANTRY SELECTABLE IGNORED_IN_GUI\nBody = ActiveBody Body\nMaxHealth = 50\nInitialHealth = 50\nEnd\nBehavior = MobMemberSlavedUpdate Slave\nEnd\nEnd\n";
    let content = crate::assets::ReceivingObjectContent::from_sources([
        ("combat-mob.ini".into(), source.into())
    ]).unwrap();
    game_logic.admit_receiving_module_content(content).unwrap();
    assert!(game_logic.ensure_host_spawn_template("GLAInfantryAngryMobNexus"));
    game_logic.templates.get_mut("GLAInfantryAngryMobNexus").unwrap()
        .set_primary_weapon_name(ANGRY_MOB_RESIDUAL_WEAPON);

    let mob_id = game_logic
        .create_object(
            "GLAInfantryAngryMobNexus",
            Team::GLA,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("angry mob nexus");
    {
        let m = game_logic.host_object(mob_id).expect("mob");
        assert!(
            is_angry_mob_nexus_template(&m.template_name),
            "template name residual must identify Angry Mob nexus"
        );
        assert!(
            m.weapon.is_some(),
            "Angry Mob nexus must bind residual aggregate fire weapon"
        );
        let w = m.weapon.as_ref().unwrap();
        assert!(
            (w.range - ANGRY_MOB_ATTACK_RANGE).abs() < 1.0,
            "Angry Mob authored AttackRange {}, got {}",
            ANGRY_MOB_ATTACK_RANGE,
            w.range
        );
        let effective_range =
            ANGRY_MOB_ATTACK_RANGE - crate::game_logic::weapon_bootstrap::PATHFIND_CELL_SIZE * 0.25;
        assert!(m.is_within_attack_range_at_distance(0, effective_range));
        assert!(!m.is_within_attack_range_at_distance(0, effective_range + 0.01));
    }

    // Near enemy inside residual range; far enemy outside.
    // High HP so multi-tick / expand residual probes do not destroy early.
    let enemy_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(50.0, 0.0, 0.0))
        .expect("near enemy");
    {
        let enemy = game_logic.host_object_mut(enemy_id).expect("enemy");
        enemy.health.current = 5_000.0;
        enemy.health.maximum = 5_000.0;
        enemy.template_mut().armor = 0.0;
    }
    let far_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(500.0, 0.0, 0.0))
        .expect("far enemy");
    {
        let far = game_logic.host_object_mut(far_id).expect("far");
        far.health.current = 5_000.0;
        far.health.maximum = 5_000.0;
        far.template_mut().armor = 0.0;
    }
    // Ally must not take residual friendly fire (fail-closed residual).
    let ally_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(40.0, 0.0, 0.0))
        .expect("ally");
    {
        let ally = game_logic.host_object_mut(ally_id).expect("ally");
        ally.health.current = 5_000.0;
        ally.health.maximum = 5_000.0;
        ally.template_mut().armor = 0.0;
    }

    let enemy_hp_before = game_logic.host_object(enemy_id).unwrap().health.current;
    let far_hp_before = game_logic.host_object(far_id).unwrap().health.current;
    let ally_hp_before = game_logic.host_object(ally_id).unwrap().health.current;

    game_logic.set_current_frame(1);
    game_logic.update_spawn_behavior_with_effects(&mut Default::default()).unwrap();
    let _ = game_logic.update_angry_mobs();

    assert_eq!(
        game_logic.angry_mobs().active_count(),
        1,
        "living Angry Mob nexus must be tracked"
    );
    // Retail SpawnBehavior (WeaponObjects.ini GLAInfantryAngryMobNexus
    // ModuleTag_05): SpawnNumber 10, InitialBurst 5 — the first 5 members
    // spawn immediately, the rest replace one per ExitDelay 5000ms.
    assert_eq!(game_logic.host_object(mob_id).unwrap().spawn_behavior.child_births().len(), ANGRY_MOB_INITIAL_MEMBERS as usize);

    let hp_after_first = game_logic.host_object(enemy_id).unwrap().health.current;
    assert!(
        hp_after_first < enemy_hp_before,
        "near enemy must take residual Angry Mob damage on first tick (before={enemy_hp_before}, after={hp_after_first})"
    );
    let dealt = enemy_hp_before - hp_after_first;
    let expected = angry_mob_damage_for_tick(ANGRY_MOB_INITIAL_MEMBERS, false);
    assert!(
        (dealt - expected).abs() < 0.01,
        "first tick damage expected {expected}, got {dealt}"
    );
    assert!(
        (game_logic.host_object(far_id).unwrap().health.current - far_hp_before).abs() < 0.01,
        "far enemy outside range must not take residual damage"
    );
    assert!(
        (game_logic.host_object(ally_id).unwrap().health.current - ally_hp_before).abs() < 0.01,
        "same-team ally must not take residual Angry Mob damage"
    );
    assert!(
        game_logic.angry_mobs().damage_applications >= 1
            && game_logic.angry_mobs().total_damage_applied > 0.0,
        "Angry Mob damage counters after first tick"
    );
    assert!(
        game_logic.angry_mobs().fire_ticks >= 1,
        "Angry Mob fire tick counter"
    );

    // Second tick only after residual interval (damage over frames).
    let mid_hp = game_logic.host_object(enemy_id).unwrap().health.current;
    game_logic.frame = 2;
    let _ = game_logic.update_angry_mobs();
    assert!(
        (game_logic.host_object(enemy_id).unwrap().health.current - mid_hp).abs() < 0.01,
        "no Angry Mob damage before tick interval"
    );
    game_logic.frame = 1 + ANGRY_MOB_TICK_INTERVAL_FRAMES;
    let _ = game_logic.update_angry_mobs();
    let hp_after_second = game_logic.host_object(enemy_id).unwrap().health.current;
    assert!(
        hp_after_second < mid_hp,
        "second fire tick after interval must apply more damage (mid={mid_hp}, after={hp_after_second})"
    );
    let dealt2 = mid_hp - hp_after_second;
    assert!(
        (dealt2 - expected).abs() < 0.01,
        "second tick damage expected {expected}, got {dealt2}"
    );

    // By the retail replace cadence (InitialBurst 5 now, then one member per
    // ExitDelay 5000ms = 150 frames) all SpawnNumber=10 members are out by
    // frame 900.
    // SpawnBehavior is sparsely solved: one update call per frame.
    for frame in 2..=900u32 {
        game_logic.frame = frame;
        tick_nexus_spawn_modules(&mut game_logic, mob_id);
    }
    let _ = game_logic.update_angry_mobs();
    assert_eq!(game_logic.host_object(mob_id).unwrap().spawn_behavior.child_births().len(), ANGRY_MOB_MAX_MEMBERS as usize);
    // C++ SpawnBehavior::computeAggregateStates sets OBJECT_STATUS_MASKED on
    // the nexus every update (SpawnBehavior.cpp:992-995) so enemies cannot
    // shoot the aggregate nexus.
    assert!(game_logic.host_object(mob_id).unwrap().status.masked);
    assert!(
        !game_logic
            .host_object(mob_id)
            .map(|o| o.is_targetable_by_enemy_of(Team::USA))
            .unwrap_or(true),
        "weapons must not acquire the aggregate nexus"
    );

    // Dead members reduce DPS; last member destroys the nexus.
    let member_ids: Vec<_> = game_logic
        .host_objects()
        .registered_values()
        .filter(|o| o.angry_mob_member && o.angry_mob_nexus_id == Some(mob_id))
        .map(|o| o.id)
        .collect();
    assert_eq!(member_ids.len() as u32, ANGRY_MOB_MAX_MEMBERS);
    if let Some(first) = member_ids.first() {
        game_logic.apply_host_damage(*first, 1000.0).unwrap();
    }
    let _ = game_logic.update_angry_mobs();
    assert_eq!(game_logic.host_object(mob_id).unwrap().spawn_behavior.child_births().len(), (ANGRY_MOB_MAX_MEMBERS - 1) as usize);
    let _ = ANGRY_MOB_INITIAL_MEMBERS;

    // ArmTheMob upgrade residual multiplies damage.
    {
        let player = game_logic.players.get_mut(&1).expect("player");
        player
            .unlocked_sciences
            .insert(UPGRADE_GLA_ARM_THE_MOB.to_string());
    }
    // Fresh near-enemy for armed damage probe (prior ticks may have killed the first).
    let armed_enemy_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(30.0, 0.0, 0.0))
        .expect("armed probe enemy");
    {
        let e = game_logic
            .host_object_mut(armed_enemy_id)
            .expect("armed enemy");
        e.health.current = 500.0;
        e.health.maximum = 500.0;
        e.template_mut().armor = 0.0;
    }
    let hp_pre_armed = game_logic
        .host_object(armed_enemy_id)
        .unwrap()
        .health
        .current;
    // Force next tick due past any prior cadence.
    game_logic.frame = game_logic
        .frame
        .saturating_add(ANGRY_MOB_TICK_INTERVAL_FRAMES + 2);
    let _ = game_logic.update_angry_mobs();
    let hp_post_armed = game_logic
        .host_object(armed_enemy_id)
        .unwrap()
        .health
        .current;
    let armed_dealt = hp_pre_armed - hp_post_armed;
    let expected_armed = angry_mob_damage_for_tick(ANGRY_MOB_MAX_MEMBERS - 1, true);
    assert!(
        armed_dealt > 0.0,
        "ArmTheMob residual must still deal damage (pre={hp_pre_armed}, post={hp_post_armed})"
    );
    assert!(
        (armed_dealt - expected_armed).abs() < 0.01,
        "armed damage expected {expected_armed}, got {armed_dealt}"
    );
}

#[test]
fn production_upgrade_researches_on_building_queue_residual() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::game_logic::buildings::ProductionKind;
    use crate::game_logic::host_upgrades::{HostUpgradeKind, UPGRADE_AMERICA_FLASHBANG};

    let mut logic = GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 5000;
    logic.add_player(player);
    ensure_test_barracks_template(&mut logic);

    let barracks_id = logic
        .create_object("TestBarracks", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("barracks");
    // Keep this research-timing fixture independent of the separate
    // low-power production-speed residual.  The test below verifies the
    // Upgrade.ini BuildTime value itself, so its lone barracks has no draw.
    logic
        .host_object_mut(barracks_id)
        .expect("barracks object")
        .power_consumed = 0;

    logic.queue_command(GameCommand {
        command_type: CommandType::QueueUpgrade {
            upgrade_name: UPGRADE_AMERICA_FLASHBANG.to_string(),
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![barracks_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    logic.process_commands();

    // PRODUCTION_UPGRADE residual sits on the producer queue.
    let (kind, qty, progress, total_time) = logic
        .host_object(barracks_id)
        .and_then(|o| o.building_data.as_ref())
        .and_then(|b| b.production_queue.first())
        .map(|i| (i.kind, i.quantity_total, i.progress, i.total_time))
        .expect("upgrade queue entry");
    assert_eq!(kind, ProductionKind::Upgrade);
    assert_eq!(qty, 1);
    assert_eq!(progress, 0.0);
    assert!(
        (total_time - HostUpgradeKind::FlashBangGrenade.retail_build_time_secs()).abs() < 0.001,
        "Upgrade.ini BuildTime must reach the producer queue, got {total_time}"
    );
    assert!(
        logic
            .get_player(0)
            .map(|p| p.has_queued_upgrade(UPGRADE_AMERICA_FLASHBANG))
            .unwrap_or(false),
        "player has queued upgrade"
    );
    assert!(
        !logic
            .get_player(0)
            .map(|p| p.has_unlocked_upgrade(UPGRADE_AMERICA_FLASHBANG))
            .unwrap_or(true),
        "not unlocked before research"
    );

    // A regular logic frame must not instant-complete a 30-second Upgrade.ini
    // entry.  Advance the remaining research time explicitly afterwards: the
    // live path clamps fixed-step catch-up to 6 steps per drive frame and
    // drops the excess (UI freeze residual), so the headless budget variant
    // — which keeps the carry-over — is the explicit research-time driver.
    logic.update();

    assert!(
        !logic
            .get_player(0)
            .map(|p| p.has_unlocked_upgrade(UPGRADE_AMERICA_FLASHBANG))
            .unwrap_or(true),
        "FlashBang must remain queued after one 1/30s logic frame"
    );
    logic.update_with_dt_budget(30.0, 910);

    assert!(
        logic
            .get_player(0)
            .map(|p| p.has_unlocked_upgrade(UPGRADE_AMERICA_FLASHBANG))
            .unwrap_or(false),
        "unlock after residual research frames"
    );
    assert!(
        logic
            .host_object(barracks_id)
            .and_then(|o| o.building_data.as_ref())
            .map(|b| b.production_queue.is_empty())
            .unwrap_or(false),
        "queue cleared after upgrade complete"
    );
    assert!(
        !logic
            .host_upgrades()
            .completed_of_kind(HostUpgradeKind::FlashBangGrenade)
            .is_empty(),
        "host registry must record FlashBang completion"
    );
}
