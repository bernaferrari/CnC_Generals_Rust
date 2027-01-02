//! Actual receiving SlavedUpdate callback order (CPP SlavedUpdate.cpp:91–261,410–674).
use crate::game_logic::TeamFactoryFixture as _;
use crate::game_logic::host_slave_drones::BattleDroneRepairState as Repair;
use crate::game_logic::{GameLogic, Player, Team};
use glam::Vec3;
fn world() -> (
    GameLogic,
    crate::game_logic::ObjectId,
    crate::game_logic::ObjectId,
) {
    let mut game = receiving_world();
    let master = game
        .create_object_for_player("OwnedSlaveMaster", 0, Vec3::ZERO)
        .unwrap();
    let drone = game
        .create_object_for_player("OwnedSlaveRepair", 0, Vec3::ZERO)
        .unwrap();
    assert!(
        game.host_object(drone)
            .unwrap()
            .motion.locomotor.selected_locomotor_definition
            .is_some(),
        "factory must bind the actual selected locomotor definition"
    );
    game.host_object_mut(drone).unwrap().work.producer_id = Some(master);
    let master_birth = (game.host_object(master).unwrap().display.visual_object_generation, game.view.visual_world_epoch);
    assert!(game.enslave_owned_drone(drone, master, master_birth));
    (game, master, drone)
}

#[test]
fn on_enslave_rejects_replaced_master_birth_but_accepts_queued_dead_original() {
    let (mut replaced, old_master, drone) = world();
    let expected = (replaced.host_object(old_master).unwrap().display.visual_object_generation, replaced.view.visual_world_epoch);
    let mut replacement = replaced.objects.remove(&old_master).unwrap();
    replacement.display.visual_object_generation += 1;
    replaced.objects.insert(old_master, replacement);
    assert!(
        !replaced.enslave_owned_drone(drone, old_master, expected),
        "same numeric ID with a new birth must not become the slave master"
    );

    let (mut queued_dead, master, drone) = world();
    let birth = (queued_dead.host_object(master).unwrap().display.visual_object_generation, queued_dead.view.visual_world_epoch);
    queued_dead
        .host_object_mut(master)
        .unwrap()
        .status
        .effectively_dead = true;
    assert!(
        queued_dead.enslave_owned_drone(drone, master, birth),
        "C++ retains the original Object pointer during queued deletion"
    );
}

/// One paired source owns both typed module data and the host projection.
/// Fresh receiving sessions use these same definitions before snapshot admission.
fn receiving_world() -> GameLogic {
    let mut game = GameLogic::new();
    // Actual authored locomotor + SlavedUpdate factory path; a mobile KindOf
    // alone is not CPP getCurLocomotor admission (SlavedUpdate.cpp:109–119).
    let text = r#"
Object OwnedSlaveMaster
 KindOf = VEHICLE SELECTABLE
 Body = ActiveBody MasterBody
  MaxHealth = 100
  InitialHealth = 100
 End
End
Object SlaveVictim
 KindOf = VEHICLE SELECTABLE
 Body = ActiveBody VictimBody
  MaxHealth = 100
  InitialHealth = 100
 End
End
Object OwnedSlaveRepair
 EnergyProduction = 20
 Body = ActiveBody DroneBody
  MaxHealth = 100
  InitialHealth = 100
 End
 KindOf = VEHICLE SELECTABLE
 Locomotor = SET_NORMAL ComancheLocomotor
 Behavior = AIUpdateInterface OwnedSlaveAI
  AutoAcquireEnemiesWhenIdle = Yes
 End
 Behavior = SlavedUpdate OwnedSlaveUpdate
  GuardMaxRange = 40
  AttackRange = 75
  ScoutRange = 75
  RepairRatePerSecond = 30
  RepairWhenBelowHealth% = 50
  RepairMinReadyTime = +66
  RepairMaxReadyTime = 66
  RepairMinWeldTime = 100
  RepairMaxWeldTime = 100
 End
End
"#;
    let mut parser = crate::assets::IniParser::new();
    parser.parse_ini_content(text, "slaved-owner.ini").unwrap();
    assert!(parser.get_definition("OwnedSlaveRepair").is_some());
    game.admit_receiving_module_content(
        crate::assets::ReceivingObjectContent::from_sources([(
            "slaved-owner.ini".into(),
            text.into(),
        )])
        .unwrap(),
    )
    .unwrap();
    let data = game.definitions.templates["OwnedSlaveRepair"]
        .ai.slaved_update_metadata
        .as_ref()
        .unwrap();
    assert_eq!((data.min_ready_frames, data.min_weld_frames), (2, 3));
    assert_eq!(data.repair_priority_percent, 50);
    game.add_player(Player::new(0, Team::USA, "owner", true));
    game
}

#[test]
fn receiving_repair_runs_unpack_extend_then_real_healing_once_without_peer_influence() {
    let (mut game, master, drone) = world();
    let (mut peer, peer_master, peer_drone) = world();
    game.timing.frame = 100;
    peer.timing.frame = 700;
    game.host_object_mut(master)
        .unwrap()
        .internal_change_health(-60.0);
    game.update_owned_slaved_object(drone)
        .expect("valid slaved fixture");
    assert_eq!(
        game.host_object(drone)
            .unwrap()
            .squad.slaved_update
            .as_ref()
            .unwrap()
            .repair_state,
        Repair::Unpacking
    );
    assert_eq!(game.host_object(master).unwrap().active_body_ledger.health.current, 40.0);
    for _ in 0..15 {
        game.update_owned_slaved_object(drone)
            .expect("valid slaved fixture");
    }
    assert_eq!(
        game.host_object(drone)
            .unwrap()
            .squad.slaved_update
            .as_ref()
            .unwrap()
            .repair_state,
        Repair::Ready
    );
    for _ in 0..2 {
        game.update_owned_slaved_object(drone)
            .expect("valid slaved fixture");
    }
    assert_eq!(
        game.host_object(drone)
            .unwrap()
            .squad.slaved_update
            .as_ref()
            .unwrap()
            .repair_state,
        Repair::Extending
    );
    for _ in 0..5 {
        game.update_owned_slaved_object(drone)
            .expect("valid slaved fixture");
    }
    assert_eq!(
        game.host_object(drone)
            .unwrap()
            .squad.slaved_update
            .as_ref()
            .unwrap()
            .repair_state,
        Repair::Welding
    );
    assert_eq!(game.host_object(master).unwrap().active_body_ledger.health.current, 41.0);
    assert_eq!(game.observations.combat.battle_drone_repairs, 1);
    peer.update_owned_slaved_object(peer_drone)
        .expect("valid slaved fixture");
    assert_eq!(peer.host_object(peer_master).unwrap().active_body_ledger.health.current, 100.0);
    assert_eq!(game.host_object(master).unwrap().active_body_ledger.health.current, 41.0);
}
#[test]
fn slaver_death_release_restores_owned_power_before_spawn_teardown() {
    let (mut owner, master, drone) = world();
    let (mut peer, peer_master, peer_drone) = world();
    assert_eq!((master, drone), (peer_master, peer_drone));
    owner.set_owned_passenger_held(drone, true, &mut Default::default());
    peer.set_owned_passenger_held(peer_drone, true, &mut Default::default());
    assert_eq!(owner.get_player(0).unwrap().power_produced, 0);
    owner.stop_owned_slaved_effects(drone, &mut Default::default());
    let object = owner.host_object(drone).unwrap();
    assert!(!object.is_held_disabled());
    assert!(!object.status.unselectable);
    assert!(object.squad.slaved_update.as_ref().unwrap().master.is_none());
    assert_eq!(object.work.producer_id, Some(master), "SpawnBehavior clears the producer after stopSlavedEffects");
    assert_eq!(owner.get_player(0).unwrap().power_produced, 20, "release restores power now");
    assert_eq!(peer.get_player(0).unwrap().power_produced, 0);
    assert!(peer.host_object(peer_drone).unwrap().is_held_disabled());
}

#[test]
fn missing_master_stops_slave_effects_before_unmanned_idle() {
    let (mut game, master, drone) = world();
    game.set_owned_passenger_held(drone, true, &mut Default::default());
    // Remove the physical member as well; keep the slave's saved secondary
    // reference untouched to exercise missing-master resolution on update.
    game.take_object_for_physical_retirement(master, &mut Default::default())
        .unwrap()
        .expect("installed master at physical removal");
    game.events.economy_events.clear();
    game.update_owned_slaved_object(drone)
        .expect("valid slaved fixture");
    let owner = game.host_object(drone).unwrap();
    assert!(!owner.status.unselectable);
    assert!(!owner.status.disabled.held);
    assert!(owner.status.disabled.unmanned);
    assert_eq!(owner.ai_state(), crate::game_logic::AIState::Idle);
    assert_eq!(owner.squad.slaved_update.as_ref().unwrap().master, None);
    assert_eq!(
        owner.squad.slaved_update.as_ref().unwrap().guard_offset,
        Vec3::ZERO
    );
    game.events.economy_events.complete_boundary();
    let power: Vec<_> = game.events.economy_events.take_completed().into_iter()
        .filter(|event| event.player_id == 0)
        .map(|event| event.power_available)
        .collect();
    assert_eq!(power, [20, 0], "HELD release restores power before UNMANNED removes it");
}

#[test]
fn missing_master_unmanned_debits_live_power_before_the_next_tick() {
    let (mut owner, master, drone) = world();
    let (peer, peer_master, peer_drone) = world();
    assert_eq!((master, drone), (peer_master, peer_drone));
    assert_eq!(owner.get_player(0).unwrap().power_produced, 20);
    owner.host_object_mut(master).unwrap().status.effectively_dead = true;
    let slave = owner.host_object_mut(drone).unwrap();
    slave.veterancy.experience.level = crate::game_logic::VeterancyLevel::Elite;
    slave.veterancy.experience.current = 200.0;
    // Elite rank implies the veterancy upgrade already activated the module.
    slave.condition.healing.default_auto_heal = Some(crate::game_logic::host_heal::HostDefaultAutoHealData {
        upgrade_active: true,
        ..crate::game_logic::host_heal::HostDefaultAutoHealData::new()
    });

    owner.update_owned_slaved_object(drone).unwrap();

    let slave = owner.host_object(drone).unwrap();
    assert!(slave.status.disabled.unmanned);
    assert!(slave.squad.slaved_update.as_ref().unwrap().master.is_none());
    assert_eq!(slave.ai_state(), crate::game_logic::AIState::Idle);
    assert_eq!(owner.get_player(0).unwrap().power_produced, 0);
    assert_eq!(slave.veterancy.experience.level, crate::game_logic::VeterancyLevel::Rookie);
    assert_eq!(slave.veterancy.experience.current, 0.0);
    assert!(!slave.condition.healing.default_auto_heal.as_ref().unwrap().upgrade_active);
    let cues = owner.feedback.health_events.take_disable_audio();
    assert!(cues.iter().any(|cue| cue.object == drone && cue.token == "SplatterVehiclePilotsBrain"));
    assert_eq!(peer.get_player(0).unwrap().power_produced, 20);
    assert!(!peer.host_object(peer_drone).unwrap().status.disabled.unmanned);
}

#[test]
fn normal_encoded_save_preserves_exact_repair_wait_and_resumed_body_healing() {
    let (mut game, master, drone) = world();
    game.host_object_mut(master)
        .unwrap()
        .internal_change_health(-60.0);
    game.update_owned_slaved_object(drone)
        .expect("valid slaved fixture");
    for _ in 0..7 {
        game.update_owned_slaved_object(drone)
            .expect("valid slaved fixture");
    }
    let saved = game
        .host_object(drone)
        .unwrap()
        .squad.slaved_update
        .clone()
        .unwrap();
    let directory = tempfile::TempDir::new().unwrap();
    let mut manager = crate::save_load::SaveFileManager::with_save_directory(directory.path());
    manager.init().unwrap();
    let info = crate::save_load::SaveGameInfo {
        filename: "slave_owner".into(),
        display_name: "Slaved continuation".into(),
        description: "Actual module wait".into(),
        map_name: "SlaveOwnerMap".into(),
        pristine_map_name: None,
        campaign_side: None,
        mission_number: None,
        save_date: std::time::SystemTime::now(),
        game_version: env!("CARGO_PKG_VERSION").into(),
        play_time: std::time::Duration::ZERO,
        difficulty: crate::save_load::GameDifficulty::Medium,
        save_type: crate::save_load::SaveFileType::Normal,
    };
    manager.save_game("slave_owner", &game, &info).unwrap();
    let crate::save_load::DecodedGameSave {
        snapshot: decoded, ..
    } = manager.load_game_snapshot("slave_owner").unwrap();
    // Admit the same paired content and player defaults before the saved roster.
    let mut restored = receiving_world();
    manager
        .restore_game_snapshot(&decoded, &mut restored)
        .unwrap();
    let actual = restored
        .host_object(drone)
        .unwrap()
        .squad.slaved_update
        .as_ref()
        .unwrap();
    assert_eq!(actual.master, saved.master);
    assert_eq!(actual.guard_offset, saved.guard_offset);
    assert_eq!(actual.frames_to_wait, saved.frames_to_wait);
    assert_eq!(actual.repair_state, saved.repair_state);
    assert_eq!(actual.repairing, saved.repairing);
    for _ in 0..15 {
        game.update_owned_slaved_object(drone)
            .expect("valid slaved fixture");
        restored
            .update_owned_slaved_object(drone)
            .expect("valid slaved fixture");
    }
    assert_eq!(
        restored.host_object(master).unwrap().active_body_ledger.health.current,
        game.host_object(master).unwrap().active_body_ledger.health.current
    );
    assert!(restored.host_object(master).unwrap().active_body_ledger.health.current > 40.0);
    // CPP xfer stores m_slaver verbatim; a removed master is resolved by the
    // next actual update, not rejected or repaired by loading.
    // Remove the physical member as well; keep the slave's saved secondary
    // reference untouched to exercise missing-master resolution on update.
    game.take_object_for_physical_retirement(master, &mut Default::default())
        .unwrap()
        .expect("installed master at physical removal");
    manager.save_game("slave_missing", &game, &info).unwrap();
    let crate::save_load::DecodedGameSave {
        snapshot: missing, ..
    } = manager.load_game_snapshot("slave_missing").unwrap();
    let mut lost = receiving_world();
    manager.restore_game_snapshot(&missing, &mut lost).unwrap();
    assert_eq!(
        lost.host_object(drone)
            .unwrap()
            .squad.slaved_update
            .as_ref()
            .unwrap()
            .master,
        Some(master)
    );
    assert!(!lost.host_object(drone).unwrap().status.disabled.unmanned);
    lost.update_owned_slaved_object(drone)
        .expect("valid slaved fixture");
    assert_eq!(
        lost.host_object(drone)
            .unwrap()
            .squad.slaved_update
            .as_ref()
            .unwrap()
            .master,
        None
    );
    assert!(lost.host_object(drone).unwrap().status.disabled.unmanned);
}

#[test]
fn captured_master_transfers_actual_slave_owner_before_repair_observation() {
    let (mut game, master, drone) = world();
    let (peer, _, peer_drone) = world();
    game.add_player(Player::new(1, Team::China, "captor", false));
    assert!(game.transfer_object_to_player(master, 1).unwrap());
    game.update_owned_slaved_object(drone)
        .expect("valid slaved fixture");
    let slave = game.host_object(drone).unwrap();
    assert_eq!(slave.team, Team::China);
    assert_eq!(slave.owner_player_id, Some(1));
    assert_eq!(slave.squad.slaved_update.as_ref().unwrap().master, Some(master));
    assert_eq!(
        peer.host_object(peer_drone).unwrap().owner_player_id,
        Some(0)
    );
}

#[test]
fn missing_selected_locomotor_ages_countdown_without_slave_effects() {
    let (mut game, master, drone) = world();
    game.host_object_mut(master)
        .unwrap()
        .internal_change_health(-60.0);
    game.host_object_mut(drone)
        .unwrap()
        .motion.locomotor.selected_locomotor_definition = None;
    let before = game
        .host_object(drone)
        .unwrap()
        .squad.slaved_update
        .clone()
        .unwrap();
    assert_eq!(before.frames_to_wait, 0);
    let random_before = game.timing.logic_random.seed_words();
    // C++ SlavedUpdate.cpp:94–124 ages/restarts the low-priority countdown
    // before getCurLocomotor can return null; only the later effects are gated.
    for expected_wait in [7, 6, 5, 4, 3, 2, 1, 7] {
        game.update_owned_slaved_object(drone)
            .expect("valid slaved fixture");
        let owner = game.host_object(drone).unwrap();
        let after = owner.squad.slaved_update.as_ref().unwrap();
        assert_eq!(after.frames_to_wait, expected_wait);
        assert_eq!(after.repair_state, before.repair_state);
        assert_eq!(after.repairing, before.repairing);
        assert_eq!(after.master, before.master);
        assert_eq!(after.guard_offset, before.guard_offset);
        assert!(owner.movement.path.is_empty());
        assert_eq!(game.host_object(master).unwrap().active_body_ledger.health.current, 40.0);
        assert_eq!(game.observations.combat.battle_drone_repairs, 0);
        assert_eq!(game.timing.logic_random.seed_words(), random_before);
    }
}

fn move_goal(game: &GameLogic, drone: crate::game_logic::ObjectId) -> [f32; 3] {
    let owner = game.host_object(drone).unwrap();
    let goal = owner
        .movement
        .path
        .last()
        .copied()
        .expect("actual Slaved move must install a receiving path");
    assert_eq!(owner.motion.navigation.requested_destination, Some(goal));
    assert_eq!(owner.motion.navigation.path_goal_position, Some(goal));
    assert!(!owner.motion.navigation.waiting_for_path);
    assert!(owner.status.moving);
    [goal.x, goal.y, goal.z]
}

#[test]
fn slaved_update_recalls_past_two_times_guard_max() {
    let (mut game, master, drone) = world();
    game.set_fixture_object_position(master, Vec3::new(100.0, 0.0, 0.0));
    game.host_object_mut(drone)
        .unwrap()
        .squad.slaved_update
        .as_mut()
        .unwrap()
        .guard_offset = Vec3::ZERO;
    game.update_owned_slaved_object(drone)
        .expect("valid slaved fixture");
    assert_eq!(move_goal(&game, drone), [100.0, 0.0, 0.0]);
    assert_eq!(
        game.host_object(drone).unwrap().ai_state(),
        crate::game_logic::AIState::Moving
    );
}
#[test]
fn slaved_update_scouts_ahead_of_actual_master_path() {
    let (mut game, master, drone) = world();
    game.host_object_mut(master).unwrap().movement
        .set_path_coords(vec![Vec3::ZERO, Vec3::new(200.0, 0.0, 0.0)]);
    game.update_owned_slaved_object(drone)
        .expect("valid slaved fixture");
    assert_eq!(move_goal(&game, drone), [75.0, 0.0, 0.0]);
}
#[test]
fn slaved_update_moves_toward_master_victim_not_nearest_enemy() {
    let (mut game, master, drone) = world();
    game.add_player(Player::new(1, Team::China, "enemy", false));
    // SlaveVictim is admitted alongside the master and drone above.
    let far = game
        .create_object_for_player("SlaveVictim", 1, Vec3::new(200.0, 0.0, 0.0))
        .unwrap();
    let _near = game
        .create_object_for_player("SlaveVictim", 1, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    game.host_object_mut(master).unwrap().targeting.target = Some(far);
    game.update_owned_slaved_object(drone)
        .expect("valid slaved fixture");
    assert_eq!(move_goal(&game, drone), [75.0, 0.0, 0.0]);
    assert_eq!(
        game.host_object(drone).unwrap().targeting.target,
        None,
        "Slaved attack logic issues movement, not forced weapon targeting"
    );
}

/// Shared authored fixture admission used by real containing slave controls.
/// Definition values are explicit fixture inputs; no name-based runtime logic.
pub(in crate::game_logic) fn install_slave_fixture(
    game: &mut GameLogic,
    kind: crate::game_logic::host_slave_drones::SlaveDroneKind,
) {
    use crate::game_logic::host_slave_drones::SlaveDroneKind;
    let name = kind.template_name();
    let primary = match kind {
        SlaveDroneKind::Battle => "BattleDroneMachineGun",
        SlaveDroneKind::Hellfire => "HellfireMissileWeapon",
        SlaveDroneKind::Scout => "",
    };
    // The actual authored Object needs its originating module namespace. Admit
    // every kind once: callers may request Scout then Battle before spawning.
    let text = [
        SlaveDroneKind::Scout,
        SlaveDroneKind::Battle,
        SlaveDroneKind::Hellfire,
    ]
    .into_iter()
    .map(|kind| {
        let (rate, vision) = match kind {
            SlaveDroneKind::Battle => (10, 150),
            SlaveDroneKind::Hellfire => (0, 100),
            SlaveDroneKind::Scout => (0, 150),
        };
        let name = kind.template_name();
        let upgrade = kind.upgrade_name();
        // Retail FactionUnit.ini authors the drone guns as a WeaponSet row.
        let weapon_set = match kind {
            SlaveDroneKind::Battle => {
                " WeaponSet\n  Conditions = None\n  Weapon = PRIMARY BattleDroneMachineGun\n End\n"
            }
            SlaveDroneKind::Hellfire => {
                " WeaponSet\n  Conditions = None\n  Weapon = PRIMARY HellfireMissileWeapon\n End\n"
            }
            SlaveDroneKind::Scout => "",
        };
        // Retail Scout/Hellfire drones author StealthDetectorUpdate
        // (DetectionRate 500, no DetectionRange → vision-range fallback);
        // BattleDrone authors none.
        let detector = match kind {
            SlaveDroneKind::Scout | SlaveDroneKind::Hellfire => {
                " Behavior = StealthDetectorUpdate FixtureDetector\n  DetectionRate = 500\n  CanDetectWhileGarrisoned = No\n  CanDetectWhileContained = No\n End\n"
            }
            SlaveDroneKind::Battle => "",
        };
        format!(
            r#"
Object {name}
 KindOf = VEHICLE SELECTABLE
 Body = ActiveBody FixtureSlaveBody
  MaxHealth = 100
  InitialHealth = 100
 End
{weapon_set} VisionRange = {vision}
{detector}
 Locomotor = SET_NORMAL ComancheLocomotor
 Behavior = AIUpdateInterface FixtureSlaveAI
  AutoAcquireEnemiesWhenIdle = Yes
 End
 Behavior = SlavedUpdate FixtureSlaved
  GuardMaxRange = 35
  GuardWanderRange = 35
  AttackRange = 75
  ScoutRange = 75
  RepairRatePerSecond = {rate}
  RepairWhenBelowHealth% = 60
  RepairMinReadyTime = 300
  RepairMaxReadyTime = 750
  RepairMinWeldTime = 1000
  RepairMaxWeldTime = 1500
  RepairMinAltitude = 5
  RepairMaxAltitude = 10
  StayOnSameLayerAsMaster = Yes
 End
 ; Retail drones free the producer upgrade through their authored Die module.
 Behavior = UpgradeDie FixtureUpgradeDie
  DeathTypes = ALL
  UpgradeToRemove = {upgrade}
 End
End
"#
        )
    })
    .collect::<Vec<_>>()
    .join("\n");
    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(&text, "containing-slave-owner.ini")
        .unwrap();
    let mut template = GameLogic::build_template_from_object_definition(
        name,
        parser.get_definition(name).unwrap(),
        None,
    );
    if !primary.is_empty() {
        template.set_primary_weapon_name(primary);
    }
    // Weapon.ini: HumveeGun129375, Hellfire129470, BattleDrone133256.
    // These are explicit receiving inputs, never an ambient bootstrap snapshot.
    let mut weapons: std::collections::HashMap<String, generals_sim::weapon::WeaponDefinition> = game
        .rules.combat_rules.weapon_definition_base
        .as_ref()
        .map(generals_sim::weapon::WeaponCatalog::override_draft)
        .unwrap_or_default();
    crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
        &mut weapons,
        r#"
Weapon HumveeGun
 PrimaryDamage = 10
 PrimaryDamageRadius = 0
 AttackRange = 150
 DamageType = COMANCHE_VULCAN
 DeathType = NORMAL
 WeaponSpeed = 600
 ProjectileObject = NONE
 FireFX = WeaponFX_TechnicalGunFire
 VeterancyFireFX = HEROIC WeaponFX_GenericMachineGunFireWithRedTracers
 FireSound = HumveeWeapon
 RadiusDamageAffects = ALLIES ENEMIES NEUTRALS
 DelayBetweenShots = 200
 ClipSize = 0
 ClipReloadTime = 0
End
Weapon BattleDroneMachineGun
 PrimaryDamage = 1
 PrimaryDamageRadius = 0
 AttackRange = 110
 DamageType = SMALL_ARMS
 DeathType = NORMAL
 WeaponSpeed = 999999
 ProjectileObject = NONE
 FireFX = WeaponFX_TechnicalGunFire
 FireSound = BattleDroneWeapon
 RadiusDamageAffects = ENEMIES NEUTRALS
 DelayBetweenShots = 100
 ClipSize = 0
 ClipReloadTime = 0
 WeaponBonus = PLAYER_UPGRADE DAMAGE 125%
End
Weapon HellfireMissileWeapon
 PrimaryDamage = 40
 PrimaryDamageRadius = 5
 ScatterRadiusVsInfantry = 10
 AttackRange = 150
 DamageType = EXPLOSION
 DeathType = EXPLODED
 WeaponSpeed = 600
 ProjectileObject = MissileDefenderMissile
 ProjectileExhaust = MissileDefenderMissileExhaust
 ProjectileDetonationFX = WeaponFX_RocketBuggyMissileDetonation
 FireSound = MissileDefenderWeapon
 RadiusDamageAffects = ALLIES ENEMIES NEUTRALS
 DelayBetweenShots = 1000
 ClipSize = 1
 ClipReloadTime = 2000
 AutoReloadsClip = Yes
 AntiGround = Yes
 AntiAirborneVehicle = No
 AntiAirborneInfantry = No
 AcceptableAimDelta = 180
 ProjectileCollidesWith = STRUCTURES
End
"#,
        crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
    );
    parser
        .parse_ini_content(
            r#"
Object MissileDefenderMissile
 KindOf = PROJECTILE SMALL_MISSILE
 Locomotor = SET_NORMAL MissileDefenderMissileLocomotor
 Behavior = PhysicsBehavior FixtureMissilePhysics
  Mass = 1
 End
 Behavior = MissileAIUpdate FixtureMissile
  TryToFollowTarget = Yes
  FuelLifetime = 3000
  InitialVelocity = 150
  IgnitionDelay = 0
  DistanceToTravelBeforeTurning = 3
 End
End
"#,
            "receiving-slave-projectile.ini",
        )
        .unwrap();
    let definitions: Vec<_> = parser
        .get_all_definitions()
        .iter()
        .map(|(name, row)| (name.clone(), row.clone()))
        .collect();
    let weapons = weapons
        .into_values()
        .map(|rule| (rule.name.clone(), rule))
        .collect();
    if game.definitions.object_content.receiving_module_content.is_none() {
        if !game.rules.combat_rules.locomotor_definitions.is_admitted() {
            game.admit_locomotor_definitions(
                crate::fixture_content::retail_locomotors_with_missile_flight(),
            )
            .expect("Locomotor catalog admitted before Object content");
        }
        // These are the genuinely referenced masters/targets of the containing
        // fixtures. Individual tests retain their explicit local health/weapons
        // after admission; no production namespace fallback is enabled.
        let receiving = format!(
            "{text}\n{}",
            r#"
Object AmericaVehicleHumvee
 KindOf = VEHICLE SELECTABLE
 Body = ActiveBody FixtureMasterBody
  MaxHealth = 200
  InitialHealth = 200
 End
 Behavior = ObjectCreationUpgrade FixtureMasterScout
  UpgradeObject = OCL_AmericanScoutDrone
  TriggeredBy = Upgrade_AmericaScoutDrone
 End
End
Object Humvee
 KindOf = VEHICLE SELECTABLE
 Body = ActiveBody FixtureMasterBody
  MaxHealth = 200
  InitialHealth = 200
 End
 Behavior = ObjectCreationUpgrade FixtureMasterScout
  UpgradeObject = OCL_AmericanScoutDrone
  TriggeredBy = Upgrade_AmericaScoutDrone
 End
End
Object TestTank
 KindOf = VEHICLE SELECTABLE SCORE
 Body = ActiveBody FixtureTargetBody
  MaxHealth = 250
  InitialHealth = 250
 End
End
Object TestInfantry
 KindOf = INFANTRY SELECTABLE SCORE
 Body = ActiveBody FixtureTargetBody
  MaxHealth = 80
  InitialHealth = 80
 End
 ; C++ markAsDetected runs on the victim's StealthUpdate module; stealth
 ; fixtures must author one (retail stealthed infantry carry InnateStealth).
 Behavior = StealthUpdate FixtureEnemyStealth
  StealthDelay = 2000
  InnateStealth = Yes
 End
End
Object MissileDefenderMissile
 KindOf = PROJECTILE SMALL_MISSILE
 Locomotor = SET_NORMAL MissileDefenderMissileLocomotor
 Behavior = PhysicsBehavior FixtureMissilePhysics
  Mass = 1
 End
 Behavior = MissileAIUpdate FixtureMissile
  TryToFollowTarget = Yes
  FuelLifetime = 3000
  InitialVelocity = 150
  IgnitionDelay = 0
  DistanceToTravelBeforeTurning = 3
 End
End
"#
        );
        game.admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "containing-slave-owner.ini".into(),
                receiving,
            )])
            .unwrap(),
        )
        .unwrap();
    }
    game.admit_weapon_content_snapshot(weapons, &definitions)
        .unwrap();
    for name in ["AmericaVehicleHumvee", "Humvee"] {
        if let Some(master) = game.definitions.templates.get_mut(name) {
            master.set_primary_weapon_name("HumveeGun");
        }
    }

    assert!(template.ai.slaved_update_metadata.is_some());
    game.definitions.templates.insert(name.into(), template);
}

fn named_master_team(game: &mut GameLogic, master: crate::game_logic::ObjectId) -> u32 {
    let identity = {
        let mut factory = game.team_factory.lock().unwrap();
        factory
            .init_team_owned(
                "SlaveMasterTeam".into(),
                "owner".into(),
                false,
                None,
                Some(0),
            )
            .unwrap();
        let team = factory.create_inactive_team("SlaveMasterTeam").unwrap();
        let identity = team.read().unwrap().get_id();
        identity
    };
    assert!(game.set_host_object_team(master, identity).unwrap());
    identity
}

#[test]
fn same_player_hostile_team_slave_defects_to_exact_master_instance_before_repair() {
    let (mut game, master, drone) = world();
    let (peer, _, peer_drone) = world();
    let old = game.host_object(drone).unwrap().identity.team_instance_id.unwrap();
    let destination = named_master_team(&mut game, master);
    // A newer same-name sibling cannot become the destination by name lookup.
    game.team_factory
        .lock()
        .unwrap()
        .create_inactive_team("SlaveMasterTeam")
        .unwrap();
    game.team_factory
        .lock()
        .unwrap()
        .instances()
        .find_by_id(destination)
        .unwrap()
        .write()
        .unwrap()
        .set_override_team_relationship(old, game_engine::common::game_common::Relationship::Enemies);
    game.host_object_mut(drone).unwrap().set_ai_attitude_i8(2);
    game.update_owned_slaved_object(drone)
        .expect("valid slaved fixture");
    let slave = game.host_object(drone).unwrap();
    assert_eq!(slave.identity.team_instance_id, Some(destination));
    assert_eq!(slave.identity.team_instance_name, "SlaveMasterTeam");
    assert_eq!(slave.owner_player_id, Some(0));
    assert_eq!(slave.orders.ai_attitude, 0);
    assert!(
        !slave.is_undetected_defector(),
        "CPP defect(masterTeam, 0) grants no cover"
    );
    assert_eq!(slave.squad.slaved_update.as_ref().unwrap().master, Some(master));
    let factory = game.team_factory.lock().unwrap();
    assert!(
        !factory
            .instances()
            .find_by_id(old)
            .unwrap()
            .read()
            .unwrap()
            .has_member(drone.0)
    );
    assert_eq!(
        factory
            .instances()
            .find_by_id(destination)
            .unwrap()
            .read()
            .unwrap()
            .get_members(),
        &[drone.0, master.0]
    );
    assert_eq!(
        peer.host_object(peer_drone).unwrap().identity.team_instance_id,
        Some(old)
    );
}

#[test]
fn slave_defect_uses_original_contained_sold_and_construction_status_gates() {
    for gate in 0..3 {
        let (mut game, master, drone) = world();
        let old = game.host_object(drone).unwrap().identity.team_instance_id.unwrap();
        let destination = named_master_team(&mut game, master);
        game.team_factory
            .lock()
            .unwrap()
            .instances()
            .find_by_id(destination)
            .unwrap()
            .write()
            .unwrap()
            .set_override_team_relationship(old, game_engine::common::game_common::Relationship::Enemies);
        let (object, partition) = game.host_object_and_partition_mut(drone).unwrap();
        match gate {
            0 => object.set_contained_by_with_partition_owner(Some(master), true, partition),
            1 => object.status.sold = true,
            _ => object.status.under_construction = true,
        }
        game.update_owned_slaved_object(drone)
            .expect("valid slaved fixture");
        assert_eq!(game.host_object(drone).unwrap().identity.team_instance_id, Some(old));
        assert!(game.host_object(drone).unwrap().abilities.interactions.defection_helper.is_none());
    }
    let (mut game, master, drone) = world();
    let destination = named_master_team(&mut game, master);
    game.host_object_mut(drone).unwrap().work.construction.percent = 0.2;
    assert!(
        game.defect_host_object(drone, destination, 0),
        "CPP gates the status bit, not a progress epsilon"
    );
}

#[test]
fn spotting_clear_and_reapply_restart_busy_clock_twice_at_unchanged_rof() {
    let mut game = GameLogic::new();
    let mut gun = generals_sim::weapon::WeaponDefinition::new("SpottingClockGun".into());
    gun.primary_damage = 1.0;
    gun.attack_range = 100.0;
    gun.min_delay_between_shots = 30;
    gun.max_delay_between_shots = 90;
    gun.clip_size = 0;
    game.admit_receiving_weapon_snapshot(vec![("SpottingClockGun".into(), gun)]).unwrap();
    game.admit_object_ini_sources([("spotting-clock.ini".into(), r#"
Object SpottingClockMaster
 KindOf = VEHICLE CAN_ATTACK
 Body = ActiveBody Body
  MaxHealth = 100
  InitialHealth = 100
 End
 Behavior = AIUpdateInterface AI
 End
 WeaponSet
  Conditions = None
  Weapon = PRIMARY SpottingClockGun
 End
End
Object SpottingClockDrone
 KindOf = VEHICLE
 Body = ActiveBody Body
  MaxHealth = 100
  InitialHealth = 100
 End
 Locomotor = SET_NORMAL ComancheLocomotor
 Behavior = AIUpdateInterface AI
 End
 Behavior = SlavedUpdate Slave
  GuardMaxRange = 40
  AttackRange = 75
  AttackWanderRange = 0
  DistToTargetToGrantRangeBonus = 100
 End
End
Object SlaveVictim
 KindOf = VEHICLE SELECTABLE
 Body = ActiveBody Body
  MaxHealth = 100
  InitialHealth = 100
 End
End
"#.into())]).unwrap();
    // One authored catalog is admitted before any of its live Objects.
    game.add_player(Player::new(0, Team::USA, "owner", true));
    let master = game.create_object_for_player("SpottingClockMaster", 0, Vec3::ZERO).unwrap();
    let drone = game.create_object_for_player("SpottingClockDrone", 0, Vec3::ZERO).unwrap();
    let victim = game.create_object_for_player("SlaveVictim", 0, Vec3::new(20.0, 0.0, 0.0)).unwrap();
    let birth = (game.objects[&master].display.visual_object_generation, game.view.visual_world_epoch);
    assert!(game.enslave_owned_drone(drone, master, birth));
    let object = game.objects.get_mut(&master).unwrap();
    object.targeting.target = Some(victim);
    object.armament.bonuses.drone_spotting = true;
    let weapon = object.armament.weapon.as_mut().unwrap();
    weapon.next_fire_frame = 100;
    weapon.frame_clock_active = true;
    // A future deadline alone does not change Weapon::getStatus from READY.
    weapon.frame_clock_status = crate::game_logic::object::WeaponFireStatus::BetweenFiringShots;
    game.timing.frame = 35;
    let expected = game_engine::common::random_value::SessionRandom::from_state(game.timing.logic_random.snapshot());
    expected.next_int(30, 90);
    let delay = expected.next_int(30, 90) as u32;
    game.update_owned_slaved_object(drone).unwrap();
    assert!(game.objects[&master].armament.bonuses.drone_spotting);
    assert_eq!(game.objects[&master].armament.weapon.as_ref().unwrap().next_fire_frame, 35 + delay);
    assert_eq!(game.timing.logic_random.seed_words(), expected.seed_words());
}

#[test]
fn cpp_unsigned_duration_scanner_accepts_signed_numeric_prefix() {
    let (game, _, _) = world();
    let data = game.definitions.templates["OwnedSlaveRepair"]
        .ai.slaved_update_metadata
        .as_ref()
        .expect("CPP sscanf(%u) accepts the leading plus sign");
    assert_eq!((data.min_ready_frames, data.min_weld_frames), (2, 3));
}

#[test]
fn repair_ready_transition_consumes_logic_rng_when_min_equals_max() {
    let (mut game, master, drone) = world();
    game.host_object_mut(master)
        .unwrap()
        .internal_change_health(-60.0);
    {
        let object = game.host_object_mut(drone).unwrap();
        let mut state = object.squad.slaved_update.clone().unwrap();
        state.repair_state = Repair::Unpacking;
        state.frames_to_wait = 0;
        object.squad.slaved_update = Some(state);
    }
    let expected = game_engine::common::random_value::SessionRandom::from_state(game.timing.logic_random.snapshot());
    expected.next_int(2, 2);
    game.update_owned_slaved_object(drone).unwrap();
    assert_eq!(game.timing.logic_random.seed_words(), expected.seed_words());
    let state = game.host_object(drone).unwrap().squad.slaved_update.as_ref().unwrap();
    assert_eq!(state.repair_state, Repair::Ready);
    assert_eq!(state.frames_to_wait, 2);
}

#[test]
fn enslavement_angle_uses_cpp_integer_lattice_not_continuous_real() {
    let mut game = receiving_world();
    let master = game
        .create_object_for_player("OwnedSlaveMaster", 0, Vec3::ZERO)
        .unwrap();
    let drone = game
        .create_object_for_player("OwnedSlaveRepair", 0, Vec3::ZERO)
        .unwrap();
    game.host_object_mut(drone).unwrap().work.producer_id = Some(master);
    game.timing.logic_random.script_int(0, 6, 3);
    let birth = (game.host_object(master).unwrap().display.visual_object_generation, game.view.visual_world_epoch);
    assert!(game.enslave_owned_drone(drone, master, birth));
    let offset = game.host_object(drone).unwrap().squad.slaved_update.as_ref().unwrap().guard_offset;
    assert_eq!(offset.x, 40.0 * 3.0f32.cos());
    assert_eq!(offset.z, 40.0 * 3.0f32.sin());
}
