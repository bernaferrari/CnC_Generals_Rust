//! Behavior suite extracted from the original test module.
use super::super::*;
use super::authored_snapshot_world;

#[test]
fn carpet_payload_keeps_launch_faction_after_transport_changes_team_and_restore() {
    use crate::command_system::SpecialPowerType;

    let mut source = GameLogic::new();
    ensure_strike_test_tank(&mut source);
    let caster = source
        .create_object("StrikeTestTank", Team::USA, Vec3::new(-500.0, 0.0, 0.0))
        .unwrap();
    source
        .queue_special_power_strike(&SpecialPowerType::CarpetBomb, caster, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    let transport = ObjectId(source.special_ops.deliveries.carpet_bomb.deliveries[0].transport_id);
    source.host_object_mut(transport).unwrap().team = Team::China;
    source.destroy_object(caster).unwrap();
    source.process_destroy_list();
    assert!(source.host_object(caster).is_none());

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let mut restored = GameLogic::new();
    restored.definitions.templates = source.definitions.templates.clone();
    builder.restore_from_snapshot(&snapshot, &mut restored).unwrap();

    for world in [&mut source, &mut restored] {
        // Pre-created payloads are contained on the transport with their
        // launch ownership fixed at spawn, before any release frame.
        let _ = world.update_carpet_bomb_flights();
        let payloads: Vec<_> = world.host_objects().registered_values()
            .filter(|object| object.effects.payload.carpet_bomb_payload)
            .collect();
        assert!(!payloads.is_empty());
        assert!(payloads.iter().all(|payload| payload.team == Team::USA));
    }
}

#[test]
fn carpet_live_payloads_remain_the_damage_owner_after_restore() {
    use crate::command_system::SpecialPowerType;

    const CARPET_WEAPON_INI: &str = "\
Weapon CarpetBombWeapon
  PrimaryDamage = 300.0
  PrimaryDamageRadius = 50.0
  DamageType = EXPLOSION
  DeathType = EXPLODED
  DamageDealtAtSelfPosition = Yes
  RadiusDamageAffects = ALLIES ENEMIES NEUTRALS
  ProjectileObject = NONE
  WeaponSpeed = 999999
End
";
    fn admit_carpet_weapon(world: &mut GameLogic) {
        let catalog = generals_sim::weapon::WeaponCatalog::from_ini_sources([(
            CARPET_WEAPON_INI,
            generals_sim::weapon::WeaponDefinitionLoadType::Normal,
        )])
        .expect("CarpetBombWeapon catalog");
        world.rules.combat_rules.weapon_definition_base = Some(catalog.clone());
        world.rules.combat_rules.weapon_definitions = Some(catalog);
    }
    fn drive_carpet_frame(world: &mut GameLogic, frame: u64) {
        world.set_current_frame(frame);
        world.update_carpet_bomb_flights().unwrap();
        let payloads: Vec<_> = world
            .host_objects()
            .registered_values()
            .filter(|object| object.effects.payload.carpet_bomb_payload && object.is_alive())
            .map(|object| object.id)
            .collect();
        for id in payloads {
            world.tick_native_lifecycle(id).unwrap();
        }
        world.fire_temporary_weapons_for_pending_deaths().unwrap();
        world.process_destroy_list();
        world.update_special_power_strikes().unwrap();
    }

    let mut source = GameLogic::new();
    admit_carpet_weapon(&mut source);
    ensure_strike_test_tank(&mut source);
    let caster = source.create_object("StrikeTestTank", Team::USA, Vec3::new(-500.0, 0.0, 0.0)).unwrap();
    let target = Vec3::new(40.0, 0.0, 0.0);
    let victim = source.create_object("StrikeTestTank", Team::GLA, target).unwrap();
    let enemy = source.host_object_mut(victim).unwrap();
    enemy.active_body_ledger.health.current = 5000.0;
    enemy.active_body_ledger.health.maximum = 5000.0;
    enemy.template_mut().body.armor = 0.0;
    let strike = source.queue_special_power_strike(&SpecialPowerType::CarpetBomb, caster, target).unwrap();
    assert!(source.special_power_strikes().get(strike).unwrap().delivery.is_carpet());
    let payload_ids: Vec<_> = source.special_ops.deliveries.carpet_bomb.deliveries[0]
        .payload_ids
        .iter()
        .copied()
        .map(ObjectId)
        .collect();

    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let mut restored = GameLogic::new();
    admit_carpet_weapon(&mut restored);
    restored.definitions.templates = source.definitions.templates.clone();
    builder.restore_from_snapshot(&snapshot, &mut restored).unwrap();
    assert!(restored.special_power_strikes().get(strike).unwrap().delivery.is_carpet());
    for frame in 1..350 {
        drive_carpet_frame(&mut source, frame);
        drive_carpet_frame(&mut restored, frame);
        assert_eq!(
            source.host_object(victim).unwrap().active_body_ledger.health.current,
            restored.host_object(victim).unwrap().active_body_ledger.health.current,
            "live and restored payloads diverged at frame {frame}",
        );
    }
    assert!(source.host_object(victim).unwrap().active_body_ledger.health.current < 5000.0);
    assert!(
        payload_ids.contains(&restored.host_object(victim).unwrap().condition.damage.last_damage_source.unwrap()),
        "damage source must remain the released payload object after restore"
    );
}

#[test]
fn special_power_daisy_cutter_mid_flight_save_load_still_impacts() {
    use crate::command_system::SpecialPowerType;

    let mut source = GameLogic::new();
    ensure_strike_test_tank(&mut source);

    let caster_id = source
        .create_object("StrikeTestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    let enemy_id = source
        .create_object("StrikeTestTank", Team::GLA, Vec3::new(40.0, 0.0, 0.0))
        .expect("enemy");
    {
        let enemy = source.host_object_mut(enemy_id).expect("enemy");
        enemy.active_body_ledger.health.current = 500.0;
        enemy.active_body_ledger.health.maximum = 500.0;
        enemy.template_mut().body.armor = 0.0;
    }

    // Activate at frame 0 → DaisyCutter impact at frame 90.
    source.set_current_frame(0);
    let strike_id = source
        .queue_special_power_strike(
            &SpecialPowerType::DaisyCutter,
            caster_id,
            Vec3::new(40.0, 0.0, 0.0),
        )
        .expect("DaisyCutter must queue");

    // Mid-flight: save before impact.
    source.set_current_frame(45);
    let _ = source.update_special_power_strikes();
    assert_eq!(
        source.special_power_strikes().pending_count(),
        1,
        "strike must still be queued mid-flight"
    );
    assert!(
        !source
            .special_power_strikes()
            .pending_of_kind(HostSuperweaponKind::DaisyCutter)
            .is_empty()
    );
    let health_mid = source.host_object(enemy_id).unwrap().active_body_ledger.health.current;
    assert!((health_mid - 500.0).abs() < 0.1, "no damage mid-flight");

    // Combat particle residual from activation should be present for snapshot.
    assert!(
        source.combat_particles().system_count() >= 1,
        "activation should spawn combat particle residual"
    );

    let builder = SnapshotBuilder::new();
    let snapshot = builder
        .create_world_snapshot(&source)
        .expect("snapshot mid-flight DaisyCutter");
    assert_eq!(snapshot.special_power_strikes.strikes.len(), 1);
    assert_eq!(
        snapshot.special_power_strikes.strikes[0].phase,
        HostStrikePhase::Queued
    );
    assert_eq!(snapshot.special_power_strikes.strikes[0].impact_frame, 90);
    assert!(
        !snapshot.combat_particles.systems.is_empty(),
        "combat particles must be captured in WorldSnapshot"
    );

    let mut restored = GameLogic::new();
    restored.definitions.templates = source.definitions.templates.clone();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("restore mid-flight DaisyCutter");

    assert_eq!(restored.get_current_frame(), 45);
    assert_eq!(restored.special_power_strikes().pending_count(), 1);
    let restored_strike = restored
        .special_power_strikes()
        .get(strike_id)
        .expect("pending strike must survive load");
    assert_eq!(restored_strike.impact_frame, 90);
    assert_eq!(restored_strike.phase, HostStrikePhase::Queued);
    assert!(
        restored.combat_particles().system_count() >= 1,
        "combat particle registry must restore active systems"
    );

    // Still before impact after load: no damage.
    restored.set_current_frame(89);
    let _ = restored.update_special_power_strikes();
    assert!((restored.host_object(enemy_id).unwrap().active_body_ledger.health.current - 500.0).abs() < 0.1);
    assert!(
        restored
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::DaisyCutter)
            .is_empty()
    );

    // Impact after remaining delay: damage applied.
    restored.set_current_frame(90);
    let _ = restored.update_special_power_strikes();
    assert!(
        !restored
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::DaisyCutter)
            .is_empty(),
        "DaisyCutter must complete after mid-flight load"
    );
    let enemy_after = restored.host_object(enemy_id).map(|o| o.active_body_ledger.health.current);
    assert!(
        enemy_after.is_none()
            || enemy_after == Some(0.0)
            || restored
                .host_object(enemy_id)
                .map(|o| o.status.destroyed || o.active_body_ledger.health.current < 500.0)
                .unwrap_or(true),
        "enemy must take DaisyCutter residual damage after load (got {enemy_after:?})"
    );
    let completed = restored
        .special_power_strikes()
        .get(strike_id)
        .expect("completed strike");
    assert_eq!(completed.phase, HostStrikePhase::Completed);
    assert!(completed.result.total_damage_applied > 0.0);
    assert!(completed.result.objects_hit >= 1);
}

#[test]
fn special_power_a10_mid_flight_save_load_still_impacts() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::special_power_strikes::{A10_PAYLOAD_TEMPLATE, A10_TRANSPORT};

    fn receiving_world() -> GameLogic {
        let mut world = GameLogic::new();
        let sources = format!(
            "Object StrikeCaster\nKindOf = STRUCTURE\nBody = ActiveBody Body\nMaxHealth = 5000\nInitialHealth = 5000\nEnd\nEnd\nObject StrikeTestTank\nKindOf = VEHICLE\nBody = ActiveBody Body\nMaxHealth = 200\nInitialHealth = 200\nEnd\nEnd\nObject {A10_TRANSPORT}\nKindOf = VEHICLE AIRCRAFT\nBody = ActiveBody Body\nMaxHealth = 600\nInitialHealth = 600\nEnd\nEnd\nObject {A10_PAYLOAD_TEMPLATE}\nKindOf = PROJECTILE\nBody = ActiveBody Body\nMaxHealth = 40\nInitialHealth = 40\nEnd\nEnd\n"
        );
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "a10_snapshot.ini".into(),
                    sources,
                )])
                .unwrap(),
            )
            .unwrap();
        world.override_world_size(4000., 4000.);
        let mut owner = crate::game_logic::Player::new(1, Team::USA, "A10 Owner", true);
        owner.alliance_team = 1;
        world.add_player(owner);
        let mut enemy = crate::game_logic::Player::new(2, Team::GLA, "A10 Enemy", false);
        enemy.alliance_team = 2;
        world.add_player(enemy);
        world
    }
    let mut source = receiving_world();
    let caster_id = source
        .create_object_for_player("StrikeCaster", 1, Vec3::ZERO)
        .unwrap();
    let target = Vec3::new(180., 0., 0.);
    let enemy_id = source
        .create_object_for_player("StrikeTestTank", 2, target)
        .unwrap();
    assert_eq!(source.host_object(enemy_id).unwrap().active_body_ledger.health.current, 200.);
    let mut peer = receiving_world();
    assert_eq!(
        peer.create_object_for_player("StrikeCaster", 1, Vec3::ZERO),
        Some(caster_id)
    );
    assert_eq!(
        peer.create_object_for_player("StrikeTestTank", 2, target),
        Some(enemy_id)
    );

    source.set_current_frame(100);
    let strike_id = source
        .queue_special_power_strike(&SpecialPowerType::Airstrike, caster_id, target)
        .expect("receiving controller admits actual A10 delivery");
    let jet = source
        .host_objects()
        .registered_values()
        .find(|actor| actor.aircraft.flights.a10_strike_transport.is_some() && actor.work.producer_id == Some(caster_id))
        .map(|actor| actor.id)
        .expect("queued A10 must have an actual aircraft");
    let delivery = source
        .special_ops.deliveries.a10_strike
        .delivery_for_transport(jet)
        .unwrap();
    assert_eq!(
        source.special_ops.deliveries.a10_strike.delivery_strike_id(delivery),
        Some(strike_id)
    );
    // C++ OCL delivery owns aircraft, visible payload and weapon timing. The
    // registry's old 60-frame circle is not an A10 impact oracle. Advance the
    // actual airborne producer, then save before its first damaging effect.
    for frame in 101..=130 {
        source.set_current_frame(frame);
        let _ = source.update_special_power_strikes();
        let _ = source.update_a10_strike_flights();
        assert_eq!(source.host_object(enemy_id).unwrap().active_body_ledger.health.current, 200.);
    }
    assert!(
        source
            .special_ops.deliveries.a10_strike
            .delivery_missile_ids(delivery)
            .is_empty()
    );
    assert_eq!(
        source
            .special_power_strikes()
            .get(strike_id)
            .unwrap()
            .result.multi_strike_applied,
        0
    );
    let builder = SnapshotBuilder::new();
    let snapshot = builder
        .create_world_snapshot(&source)
        .expect("actual A10 mid-flight snapshot");
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
    let mut restored = receiving_world();
    builder
        .restore_from_snapshot(&decoded, &mut restored)
        .expect("actual A10 restore");
    assert_eq!(restored.get_current_frame(), 130);
    assert!(
        !restored
            .special_power_strikes()
            .pending_of_kind(HostSuperweaponKind::A10Strike)
            .is_empty()
    );
    assert_eq!(restored.host_object(enemy_id).unwrap().active_body_ledger.health.current, 200.);
    assert_eq!(
        restored.special_ops.deliveries.a10_strike.delivery_for_transport(jet),
        Some(delivery)
    );
    assert!(
        restored.special_ops.deliveries.a10_strike.transport_lifetime_matches(
            delivery,
            jet,
            &restored
                .host_object(jet)
                .unwrap()
                .display.visual_draw_identity_token
        )
    );

    for frame in 131..=500 {
        for world in [&mut source, &mut restored] {
            world.set_current_frame(frame);
            let _ = world.update_special_power_strikes();
            let _ = world.update_a10_strike_flights();
        }
        let a = source.special_power_strikes().get(strike_id).unwrap();
        let b = restored.special_power_strikes().get(strike_id).unwrap();
        assert_eq!(
            (
                a.phase,
                a.result.multi_strike_applied,
                a.result.objects_hit,
                a.result.objects_destroyed
            ),
            (
                b.phase,
                b.result.multi_strike_applied,
                b.result.objects_hit,
                b.result.objects_destroyed
            ),
            "actual delivery continuation differs at frame {frame}"
        );
        assert_eq!(
            source
                .host_object(enemy_id)
                .map(|actor| actor.active_body_ledger.health.current),
            restored
                .host_object(enemy_id)
                .map(|actor| actor.active_body_ledger.health.current)
        );
        assert_eq!(
            source.special_ops.deliveries.a10_strike.deliveries[&delivery].impacts,
            restored.special_ops.deliveries.a10_strike.deliveries[&delivery].impacts
        );
        if a.phase == HostStrikePhase::Completed {
            break;
        }
    }
    assert!(
        !restored
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::A10Strike)
            .is_empty(),
        "actual aircraft/payload delivery must complete after restored continuation"
    );
    let strike = restored.special_power_strikes().get(strike_id).unwrap();
    assert!(strike.result.multi_strike_applied > 0);
    assert!(strike.result.objects_hit > 0);
    assert!(
        restored.special_ops.deliveries.a10_strike.deliveries[&delivery].impacts > 0,
        "completion requires an actual visible missile impact, not a registry circle"
    );
    let health = restored
        .host_object(enemy_id)
        .map(|actor| actor.active_body_ledger.health.current)
        .unwrap_or(0.);
    assert!(
        health < 200.,
        "real post-load A10 weapon damage must apply (health={health})"
    );
    assert_eq!(peer.host_object(enemy_id).unwrap().active_body_ledger.health.current, 200.);
    assert_eq!(peer.special_power_strikes().pending_count(), 0);
}
#[test]
fn save_file_roundtrip_preserves_pending_special_power_strike() {
    use crate::command_system::SpecialPowerType;
    use crate::save_load::{GameDifficulty, SaveFileManager, SaveFileType, SaveGameInfo};
    use std::time::{Duration, SystemTime};

    let save_dir = tempfile::TempDir::new().expect("temp save dir");
    let mut manager = SaveFileManager::with_save_directory(save_dir.path());
    manager.init().expect("save manager init");

    const CONTENT: &str = "Object StrikeTestTank\nKindOf = VEHICLE SELECTABLE CAN_ATTACK\nBody = ActiveBody Body\nMaxHealth = 500\nInitialHealth = 500\nEnd\nEnd\n";
    let mut source = authored_snapshot_world(CONTENT);
    let caster = source
        .create_object("StrikeTestTank", Team::USA, Vec3::ZERO)
        .expect("caster");
    let enemy = source
        .create_object("StrikeTestTank", Team::GLA, Vec3::new(10.0, 0.0, 0.0))
        .expect("enemy");
    {
        let e = source.host_object_mut(enemy).unwrap();
        e.active_body_ledger.health.current = 300.0;
        e.active_body_ledger.health.maximum = 300.0;
        e.template_mut().body.armor = 0.0;
    }
    source.set_current_frame(0);
    source
        .queue_special_power_strike(
            &SpecialPowerType::DaisyCutter,
            caster,
            Vec3::new(10.0, 0.0, 0.0),
        )
        .expect("queue");
    source.set_current_frame(30);

    let info = SaveGameInfo {
        pristine_map_name: None,
        filename: "special_power_strike_rt".to_string(),
        display_name: "Special Power Strike Roundtrip".to_string(),
        description: "residual pending strike save/load".to_string(),
        map_name: "ResidualMap".to_string(),
        campaign_side: None,
        mission_number: None,
        save_date: SystemTime::now(),
        game_version: env!("CARGO_PKG_VERSION").to_string(),
        play_time: Duration::from_secs(0),
        difficulty: GameDifficulty::Medium,
        save_type: SaveFileType::Normal,
    };
    manager
        .save_game("special_power_strike_rt", &source, &info)
        .expect("save");

    let mut loaded = authored_snapshot_world(CONTENT);
    manager
        .load_game("special_power_strike_rt", &mut loaded)
        .expect("load");

    assert_eq!(loaded.get_current_frame(), 30);
    assert_eq!(loaded.special_power_strikes().pending_count(), 1);
    loaded.set_current_frame(90);
    let _ = loaded.update_special_power_strikes();
    assert!(
        !loaded
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::DaisyCutter)
            .is_empty(),
        "file-loaded strike must complete"
    );
    let health = loaded
        .host_object(enemy)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(
        health < 300.0 || loaded.host_object(enemy).is_none(),
        "damage after file load (health={health})"
    );
}

#[test]
fn host_upgrade_capture_mid_flight_save_load_completes_unlock() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::game_logic::host_upgrades::{
        HostUpgradeKind, HostUpgradePhase, UPGRADE_INFANTRY_CAPTURE,
    };

    let mut source = GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 5000;
    source.add_player(player);
    ensure_upgrade_test_templates(&mut source);
    // C++ save admission requires the named UpgradeTemplate in the loaded
    // catalog; this fixture supplies the retail PLAYER rule to each world.
    crate::game_logic::host_upgrade_rules::register_test_upgrade(
        &mut source,
        UPGRADE_INFANTRY_CAPTURE,
        "PLAYER",
        1000,
        30,
    );

    let barracks_id = source
        .create_object("TestBarracks", Team::USA, Vec3::new(-50.0, 0.0, 0.0))
        .expect("barracks");
    // Residual C++ CommandSet authorship: Object::canProduceUpgrade walks the
    // producer's CommandSet, so the synthetic barracks carries the retail
    // AmericaBarracks producer identity for the Capture button walk.
    source
        .host_object_mut(barracks_id)
        .expect("barracks")
        .set_command_set_override(Some("AmericaBarracks".into()));
    // Stand outside the barracks/building static path footprint so post-load
    // CaptureBuilding can A* (same live gap as 12-unit spawn sitting inside
    // the structure block). Upgrade residual is what this test persists.
    let captor_id = source
        .create_object("TestInfantry", Team::USA, Vec3::new(80.0, 0.0, 0.0))
        .expect("captor");
    let building_id = source
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("building");

    // Queue capture research; do NOT update yet (mid-flight residual window).
    source.set_current_frame(20);
    source.queue_command(GameCommand {
        command_type: CommandType::QueueUpgrade {
            upgrade_name: UPGRADE_INFANTRY_CAPTURE.to_string(),
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![barracks_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    source.process_commands();

    assert!(
        source
            .get_player(0)
            .unwrap()
            .has_queued_upgrade(UPGRADE_INFANTRY_CAPTURE),
        "player research queue must hold Capture mid-flight"
    );
    assert!(
        !source
            .get_player(0)
            .unwrap()
            .has_unlocked_upgrade(UPGRADE_INFANTRY_CAPTURE),
        "must not unlock before research completes"
    );
    assert_eq!(source.host_upgrades().pending_count(), 1);
    assert!(
        !source
            .host_upgrades()
            .pending_of_kind(HostUpgradeKind::CaptureBuilding)
            .is_empty(),
        "host residual must record pending Capture research"
    );

    let builder = SnapshotBuilder::new();
    let snapshot = builder
        .create_world_snapshot(&source)
        .expect("snapshot mid-flight Capture upgrade");
    assert_eq!(snapshot.host_upgrades.entries.len(), 1);
    assert_eq!(
        snapshot.host_upgrades.entries[0].phase,
        HostUpgradePhase::Queued
    );
    assert_eq!(
        snapshot.host_upgrades.entries[0].kind,
        HostUpgradeKind::CaptureBuilding
    );
    assert!(
        snapshot.players.iter().any(|p| p
            .research_queue
            .iter()
            .any(|n| n.contains("Capture") || n == UPGRADE_INFANTRY_CAPTURE)),
        "player research_queue must also capture in-flight upgrade"
    );

    let mut restored = GameLogic::new();
    restored.add_player(Player::new(0, Team::USA, "USA", true));
    restored.definitions.templates = source.definitions.templates.clone();
    crate::game_logic::host_upgrade_rules::register_test_upgrade(
        &mut restored,
        UPGRADE_INFANTRY_CAPTURE,
        "PLAYER",
        1000,
        30,
    );
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("restore mid-flight Capture upgrade");

    assert_eq!(restored.get_current_frame(), 20);
    assert_eq!(restored.host_upgrades().pending_count(), 1);
    assert!(
        !restored
            .host_upgrades()
            .pending_of_kind(HostUpgradeKind::CaptureBuilding)
            .is_empty(),
        "host registry pending Capture must survive load"
    );
    assert!(
        restored
            .get_player(0)
            .unwrap()
            .has_queued_upgrade(UPGRADE_INFANTRY_CAPTURE),
        "player queued upgrade must survive load"
    );
    assert!(
        !restored
            .get_player(0)
            .unwrap()
            .has_unlocked_upgrade(UPGRADE_INFANTRY_CAPTURE),
        "must still be mid-research after load"
    );

    // C++ Upgrade.ini BuildTime=30s is 900 logic frames at 30 FPS.  A single
    // update must preserve the pending queue, not unlock it early.
    for _ in 0..899 {
        restored.update();
    }
    assert!(
        !restored
            .get_player(0)
            .unwrap()
            .has_unlocked_upgrade(UPGRADE_INFANTRY_CAPTURE),
        "capture must remain locked before the authored 30-second duration"
    );
    restored.update();

    assert!(
        restored
            .get_player(0)
            .unwrap()
            .has_unlocked_upgrade(UPGRADE_INFANTRY_CAPTURE),
        "capture unlock must complete after mid-flight load"
    );
    assert!(
        !restored
            .host_upgrades()
            .completed_of_kind(HostUpgradeKind::CaptureBuilding)
            .is_empty(),
        "registry must record Capture complete after load"
    );
    // The 900-frame research interval intentionally advances the simulation
    // far beyond the original test's one-frame window.  Re-establish the
    // authored in-range capture setup before testing the now-unlocked ability;
    // this keeps the assertion about snapshot/research state independent of
    // autonomous movement during the elapsed research time.
    restored.set_fixture_object_position(captor_id, Vec3::ZERO);
    let frame = restored.timing.frame;
    if let Some(captor) = restored.host_object_mut(captor_id) {
        captor.targeting.target = None;
        captor.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let captor = restored
        .host_object(captor_id)
        .expect("captor after complete");
    assert!(
        captor.has_upgrade_tag(UPGRADE_INFANTRY_CAPTURE),
        "captor must receive capture upgrade tag after post-load complete"
    );

    // Live-fixture residuals before the command (same shape as
    // capture_and_containment.rs): the authored capture reload elapsed during
    // the research window, and the local-player FOW gate needs the captor's
    // maintained sight of the target — a live game ran Object::look every
    // frame since spawn, a restored world must seed it explicitly.
    restored
        .host_object_mut(captor_id)
        .expect("captor ready")
        .set_special_power_ready_seconds(
            &crate::command_system::SpecialPowerType::RangerCaptureBuilding,
            0.0,
        );
    {
        let shroud_manager = restored.services.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        shroud.set_host_object_shroud_status(
            0,
            building_id.0,
            generals_sim::object::ObjectShroudStatus::Clear,
        );
        shroud.mark_host_object_seen(0, building_id.0);
    }

    // Ability now available.
    restored.queue_command(GameCommand {
        command_type: CommandType::CaptureBuilding {
            target_id: building_id,
        },
        player_id: 0,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![captor_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    restored.process_commands();
    let captor = restored
        .host_object(captor_id)
        .expect("captor after unlock");
    assert_eq!(
        captor.ai_state(),
        AIState::Capturing,
        "CaptureBuilding must work after mid-flight save/load + complete"
    );
}

#[test]
fn save_file_roundtrip_preserves_pending_host_upgrade() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::game_logic::host_upgrades::{HostUpgradeKind, UPGRADE_INFANTRY_CAPTURE};
    use crate::save_load::{GameDifficulty, SaveFileManager, SaveFileType, SaveGameInfo};
    use std::time::{Duration, SystemTime};

    let save_dir = tempfile::TempDir::new().expect("temp save dir");
    let mut manager = SaveFileManager::with_save_directory(save_dir.path());
    manager.init().expect("save manager init");

    const CONTENT: &str = "CommandButton CaptureUpgrade\nCommand = PLAYER_UPGRADE\nUpgrade = Upgrade_InfantryCaptureBuilding\nEnd\nCommandSet AmericaBarracks\n1 = CaptureUpgrade\nEnd\nObject TestBarracks\nKindOf = STRUCTURE FS_BARRACKS SELECTABLE CAN_ATTACK\nBuildCost = 600\nEnergyProduction = -1\nCommandSet = AmericaBarracks\nBody = ActiveBody Body\nMaxHealth = 1000\nInitialHealth = 1000\nEnd\nEnd\n";
    let mut source = authored_snapshot_world(CONTENT);
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 5000;
    source.add_player(player);
    // C++ save admission requires the named UpgradeTemplate in the loaded
    // catalog; this fixture supplies the retail PLAYER rule to each world.
    crate::game_logic::host_upgrade_rules::register_test_upgrade(
        &mut source,
        UPGRADE_INFANTRY_CAPTURE,
        "PLAYER",
        1000,
        30,
    );
    let barracks = source
        .create_object("TestBarracks", Team::USA, Vec3::ZERO)
        .expect("barracks");
    source.set_current_frame(5);
    source.queue_command(GameCommand {
        command_type: CommandType::QueueUpgrade {
            upgrade_name: UPGRADE_INFANTRY_CAPTURE.to_string(),
        },
        player_id: 0,
        command_id: 1,
        timestamp: SystemTime::now(),
        selected_units: vec![barracks],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    source.process_commands();
    assert_eq!(source.host_upgrades().pending_count(), 1);

    let info = SaveGameInfo {
        pristine_map_name: None,
        filename: "host_upgrade_rt".to_string(),
        display_name: "Host Upgrade Roundtrip".to_string(),
        description: "residual pending upgrade save/load".to_string(),
        map_name: "ResidualMap".to_string(),
        campaign_side: None,
        mission_number: None,
        save_date: SystemTime::now(),
        game_version: env!("CARGO_PKG_VERSION").to_string(),
        play_time: Duration::from_secs(0),
        difficulty: GameDifficulty::Medium,
        save_type: SaveFileType::Normal,
    };
    manager
        .save_game("host_upgrade_rt", &source, &info)
        .expect("save");

    let mut loaded = authored_snapshot_world(CONTENT);
    loaded.add_player(Player::new(0, Team::USA, "USA", true));
    crate::game_logic::host_upgrade_rules::register_test_upgrade(
        &mut loaded,
        UPGRADE_INFANTRY_CAPTURE,
        "PLAYER",
        1000,
        30,
    );
    manager
        .load_game("host_upgrade_rt", &mut loaded)
        .expect("load");

    assert_eq!(loaded.get_current_frame(), 5);
    assert_eq!(loaded.host_upgrades().pending_count(), 1);
    assert!(
        !loaded
            .host_upgrades()
            .pending_of_kind(HostUpgradeKind::CaptureBuilding)
            .is_empty()
    );
    for _ in 0..900 {
        loaded.update();
    }
    assert!(
        loaded
            .get_player(0)
            .unwrap()
            .has_unlocked_upgrade(UPGRADE_INFANTRY_CAPTURE),
        "file-loaded pending upgrade must complete"
    );
    assert!(
        !loaded
            .host_upgrades()
            .completed_of_kind(HostUpgradeKind::CaptureBuilding)
            .is_empty(),
        "file-loaded registry must record complete"
    );
}

#[test]
fn registry_owned_strikes_restore_out_of_order_deliveries_through_world_xfer() {

    for kind in [HostSuperweaponKind::ArtilleryBarrage, HostSuperweaponKind::ScudStorm, HostSuperweaponKind::CarpetBomb] {
    let mut source = GameLogic::new();
    ensure_strike_test_tank(&mut source);
    let caster = source.create_object("StrikeTestTank", Team::China, Vec3::new(-1000.0, 0.0, 0.0)).unwrap();
    let early = source.create_object("StrikeTestTank", Team::USA, Vec3::new(1000.0, 0.0, 0.0)).unwrap();
    let tied = source.create_object("StrikeTestTank", Team::USA, Vec3::new(2000.0, 0.0, 0.0)).unwrap();
    let late = source.create_object("StrikeTestTank", Team::USA, Vec3::ZERO).unwrap();
    for id in [early, tied, late] {
        let object = source.host_object_mut(id).unwrap();
        object.active_body_ledger.health.current = 10000.0;
        object.active_body_ledger.health.maximum = 10000.0;
        object.template_mut().body.armor = 0.0;
    }
    let strike_id = source.special_power_strikes_mut().queue(
        kind, caster, Team::China, Vec3::ZERO, 0,
    );
    let strike = source.special_power_strikes_mut().get_mut(strike_id).unwrap();
    let start = strike.impact_frame;
    strike.targets.points = vec![Vec3::ZERO, Vec3::new(1000.0, 0.0, 0.0), Vec3::new(2000.0, 0.0, 0.0)];
    strike.targets.shell_frames = vec![start + 2, start, start];
    source.set_current_frame(u64::from(start));
    source.update_special_power_strikes().unwrap();
    let early_health = source.host_object(early).unwrap().active_body_ledger.health.current;
    let tied_health = source.host_object(tied).unwrap().active_body_ledger.health.current;
    assert!(tied_health < 10000.0);
    assert!(early_health < 10000.0);
    assert_eq!(source.host_object(late).unwrap().active_body_ledger.health.current, 10000.0);

    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&source).unwrap();
    let bytes = snapshot.to_bytes().unwrap();
    let decoded = WorldSnapshot::from_bytes(&bytes).unwrap();

    let mut restored = GameLogic::new();
    restored.definitions.templates = source.definitions.templates.clone();
    builder.restore_from_snapshot(&decoded, &mut restored).unwrap();

    for world in [&mut source, &mut restored] {
        world.set_current_frame(u64::from(start));
        world.update_special_power_strikes().unwrap();
        assert_eq!(world.host_object(early).unwrap().active_body_ledger.health.current, early_health);
        assert_eq!(world.host_object(tied).unwrap().active_body_ledger.health.current, tied_health);
        assert_eq!(world.host_object(late).unwrap().active_body_ledger.health.current, 10000.0);
        world.set_current_frame(u64::from(start + 2));
        world.update_special_power_strikes().unwrap();
        assert_eq!(world.host_object(early).unwrap().active_body_ledger.health.current, early_health);
        assert_eq!(world.host_object(tied).unwrap().active_body_ledger.health.current, tied_health);
        assert!(world.host_object(late).unwrap().active_body_ledger.health.current < 10000.0);
        assert_eq!(world.special_power_strikes().get(strike_id).unwrap().phase, HostStrikePhase::Completed);
    }
    }
}

#[test]
fn overlapping_registry_owned_deliveries_survive_world_restore() {
    use crate::game_logic::special_power_strikes::ARTILLERY_BARRAGE_DAMAGE;

    let mut source = GameLogic::new();
    ensure_strike_test_tank(&mut source);
    let caster = source.create_object("StrikeTestTank", Team::China, Vec3::new(-1000.0, 0.0, 0.0)).unwrap();
    // All three shells share an epicenter. Keep the victim on the exposed
    // rim inside their 50-unit full-damage radius so the first crater cannot
    // shelter it from later shells and mask the exact delivery count.
    let victim = source
        .create_object("StrikeTestTank", Team::USA, Vec3::new(48.0, 0.0, 0.0))
        .unwrap();
    let object = source.host_object_mut(victim).unwrap();
    object.active_body_ledger.health.current = 10000.0;
    object.active_body_ledger.health.maximum = 10000.0;
    object.template_mut().body.armor = 0.0;
    let strike_id = source.special_power_strikes_mut().queue(
        HostSuperweaponKind::ArtilleryBarrage, caster, Team::China, Vec3::ZERO, 0,
    );
    let strike = source.special_power_strikes_mut().get_mut(strike_id).unwrap();
    let start = strike.impact_frame;
    strike.targets.points = vec![Vec3::ZERO; 3];
    strike.targets.shell_frames = vec![start + 2, start, start];

    source.set_current_frame(u64::from(start));
    source.update_special_power_strikes().unwrap();
    // The first shell lands in full. The holes they dig may shelter the
    // victim from part of every later one.
    let after_two = source.host_object(victim).unwrap().active_body_ledger.health.current;
    let second = 10000.0 - ARTILLERY_BARRAGE_DAMAGE - after_two;
    assert!(
        second > 0.25 * ARTILLERY_BARRAGE_DAMAGE && second <= ARTILLERY_BARRAGE_DAMAGE,
        "second shell did {second}"
    );
    assert_eq!(source.special_power_strikes().get(strike_id).unwrap().result.committed_deliveries, [1, 2]);

    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&source).unwrap();
    let bytes = snapshot.to_bytes().unwrap();
    let mut decoded = crate::save_load::WorldSnapshot::from_bytes(&bytes).unwrap();
    let mut restored = GameLogic::new();
    restored.definitions.templates = source.definitions.templates.clone();
    builder.restore_from_snapshot(&decoded, &mut restored).unwrap();

    let ends = [&mut source, &mut restored].map(|world| {
        world.set_current_frame(u64::from(start));
        world.update_special_power_strikes().unwrap();
        assert_eq!(world.host_object(victim).unwrap().active_body_ledger.health.current, after_two);
        world.set_current_frame(u64::from(start + 2));
        world.update_special_power_strikes().unwrap();
        let end = world.host_object(victim).unwrap().active_body_ledger.health.current;
        let third = after_two - end;
        assert!(
            third > 0.25 * ARTILLERY_BARRAGE_DAMAGE && third <= second,
            "third shell did {third}"
        );
        assert_eq!(world.special_power_strikes().get(strike_id).unwrap().phase, HostStrikePhase::Completed);
        world.update_special_power_strikes().unwrap();
        assert_eq!(world.host_object(victim).unwrap().active_body_ledger.health.current, end);
        end
    });
    assert_eq!(ends[0], ends[1], "the loaded game digs and shelters the same");
}

#[test]
fn paused_pending_commands_survive_quicksave_once_and_in_fifo_order() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::save_load::SaveFileManager;

    let directory = tempfile::tempdir().unwrap();
    let mut manager = SaveFileManager::with_save_directory(directory.path());
    manager.init().unwrap();
    let world = || {
        let mut world = authored_snapshot_world(
            "Object SavedRifle\n KindOf = INFANTRY SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n",
        );
        world.add_player(Player::new(0, Team::USA, "Local", true));
        world
    };
    let mut source = world();
    let [first, second] = [10., 20.].map(|x| {
        source.create_object_for_player("SavedRifle", 0, Vec3::X * x).unwrap()
    });
    let assign = |slot, units| GameCommand {
        command_type: CommandType::CreateTeamSlot { slot, units },
        player_id: 0,
        command_id: 0, // Equal IDs are common. They don't mean duplicate input.
        timestamp: std::time::SystemTime::UNIX_EPOCH,
        selected_units: Vec::new(),
        modifier_keys: Default::default(),
    };
    source.set_current_frame(123);
    source.set_paused(true);
    source.queue_command(assign(2, vec![first, second]));
    source.queue_command(assign(3, vec![first]));
    manager.quick_save(&source).unwrap();
    assert_eq!(source.command_queue.len(), 2);
    assert!(source.player_hotkey_squad_ids(0, 2).is_empty());

    let mut loaded = world();
    loaded.queue_command(assign(9, vec![second]));
    manager.load_game("quicksave", &mut loaded).unwrap();
    assert_eq!(loaded.get_current_frame(), 123);
    assert_eq!(loaded.command_queue, source.command_queue);
    assert!(loaded.player_hotkey_squad_ids(0, 2).is_empty());
    loaded.set_paused(false);
    loaded.update();
    assert!(!loaded.has_pending_commands());
    assert_eq!(loaded.player_hotkey_squad_ids(0, 2), [second]);
    assert_eq!(loaded.player_hotkey_squad_ids(0, 3), [first]);
    assert!(loaded.player_hotkey_squad_ids(0, 9).is_empty());
    assert_eq!(source.command_queue.len(), 2);
    source.set_paused(false);
}
