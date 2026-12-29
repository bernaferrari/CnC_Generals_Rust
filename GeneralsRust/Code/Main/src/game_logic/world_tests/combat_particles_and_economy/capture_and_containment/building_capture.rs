use super::*;

/// Retail Ranger capture authored as Object INI before the first Object
/// (ThingFactory owns every definition): SpecialAbility `StartsPaused = Yes`
/// plus an UnpauseSpecialPowerUpgrade triggered by the capture upgrade
/// (AmericaInfantry.ini). Only that module unpauses the power
/// (UnpauseSpecialPowerUpgrade.cpp upgradeImplementation). VisionRange is
/// the captor's look (ShroudClearingRange -1 -> VisionRange), which the
/// ActionManager::canCaptureBuilding FOW gate reads. Unauthored Geometry is
/// the C++ ThingTemplate default, a radius-1 sphere.
fn admit_ranger_capture_fixture(
    world: &mut GameLogic,
    target_radius: Option<f32>,
    mut extra: Vec<crate::fixture_content::FixtureObject>,
) {
    use crate::fixture_content::FixtureObject;
    use crate::game_logic::host_upgrades::UPGRADE_INFANTRY_CAPTURE;
    const CAPTURE: &str = "SpecialAbilityRangerCaptureBuilding";
    let mut target = FixtureObject::new(CAPTURE_TARGET)
        .kind_of("STRUCTURE SELECTABLE CAPTURABLE")
        .health(1200.0);
    if let Some(radius) = target_radius {
        target = target
            .field("Geometry = CYLINDER")
            .field(format!("GeometryMajorRadius = {radius}"))
            .field(format!("GeometryMinorRadius = {radius}"))
            .field("GeometryHeight = 20");
    }
    let mut objects = vec![
        FixtureObject::new(CAPTOR)
            .kind_of("INFANTRY SELECTABLE SCORE")
            .health(80.0)
            .field("VisionRange = 200")
            .walker()
            .module(format!(
                "Behavior = SpecialAbility CaptureTag\n SpecialPowerTemplate = {CAPTURE}\n UpdateModuleStartsAttack = Yes\n StartsPaused = Yes\nEnd"
            ))
            .module(format!(
                "Behavior = SpecialAbilityUpdate CaptureUpdateTag\n SpecialPowerTemplate = {CAPTURE}\n StartAbilityRange = 5\n UnpackTime = 3000\n PreparationTime = 20000\n PackTime = 2000\nEnd"
            ))
            .module(format!(
                "Behavior = UnpauseSpecialPowerUpgrade CaptureUnpauseTag\n SpecialPowerTemplate = {CAPTURE}\n TriggeredBy = {UPGRADE_INFANTRY_CAPTURE}\nEnd"
            )),
        target,
    ];
    objects.append(&mut extra);
    // C++ ProductionUpdate::queueUpgrade refuses an upgrade the producer's
    // CommandSet does not offer (Object::canProduceUpgrade).
    let actions = format!(
        "SpecialPower {CAPTURE}\n ReloadTime = 15000\nEnd\nCommandButton FixtureCaptureUpgrade\n Command = PLAYER_UPGRADE\n Upgrade = {UPGRADE_INFANTRY_CAPTURE}\nEnd\nCommandSet FixtureCaptureSet\n 1 = FixtureCaptureUpgrade\nEnd\n"
    );
    crate::fixture_content::admit_fixture_content_with_actions(world, &objects, &[], &actions);
}

#[test]
fn capture_building_upgrade_queue_complete_unlocks_capture_ability() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::game_logic::host_upgrades::{HostUpgradeKind, UPGRADE_INFANTRY_CAPTURE};

    let mut game_logic = GameLogic::new();
    // Supply explicit rules so another fixture's catalog cannot change this
    // C++ ProductionUpdate completion boundary.
    crate::game_logic::host_upgrade_rules::register_test_upgrade(
        &mut game_logic,
        UPGRADE_INFANTRY_CAPTURE,
        "PLAYER",
        1000,
        30,
    );
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 5000;
    game_logic.add_player(player);
    // Object::defect requires the target's admitted controller/default team.
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    // Without the authored StartsPaused/Unpause pair the capture power is
    // ready before the research completes, and ActionManager::canCaptureBuilding
    // (ActionManager.cpp:971-1069, getPercentReady < 1.0) would accept it.
    // The target authors a radius-10 footprint so the captor at 12 starts
    // inside StartAbilityRange 5 (edge 12 - 1 - 10 = 1).
    admit_ranger_capture_fixture(
        &mut game_logic,
        Some(10.0),
        vec![
            crate::fixture_content::FixtureObject::new("AmericaBarracks")
                .kind_of("STRUCTURE FS_BARRACKS SELECTABLE CAPTURABLE")
                .field("CommandSet = FixtureCaptureSet")
                .health(1000.0)
                .build_cost(600)
                .module("Behavior = ProductionUpdate ProductionTag\nEnd"),
        ],
    );

    let barracks_id = game_logic
        .create_object_for_player("AmericaBarracks", 0, Vec3::new(-50.0, 0.0, 0.0))
        .expect("barracks");
    assert!(
        game_logic
            .host_object(barracks_id)
            .map(|b| b.work.building_data.is_some() && b.is_constructed())
            .unwrap_or(false),
        "barracks must be a constructed producer for QueueUpgrade"
    );

    let captor_id = game_logic
        .create_object_for_player(CAPTOR, 0, Vec3::new(12.0, 0.0, 0.0))
        .expect("captor");
    let building_id = game_logic
        .create_object_for_player(CAPTURE_TARGET, 2, Vec3::new(0.0, 0.0, 0.0))
        .expect("building");

    // C++ ActionManager::canCaptureBuilding runs isObjectShroudedForAction
    // (ActionManager.cpp:76-102) — the local player must see the target. The
    // host consults its map shroud, so this fixture registers the
    // captor's look and refreshes vision before issuing CaptureBuilding (a
    // live game would have run Object::look every frame since spawn).
    // A C++ match initializes the shroud grid at map load; without it every
    // look computes Hidden and the FOW gate would refuse the capture.
    game_logic
        .services.world_services
        .shroud()
        .lock()
        .expect("shroud")
        .init_shroud_grid(512.0, 512.0);
    game_logic.update_main_crate_vision();
    game_logic.queue_command(GameCommand {
        command_type: CommandType::CaptureBuilding {
            target_id: building_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![captor_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    let captor = game_logic.host_object(captor_id).expect("captor");
    assert_ne!(captor.ai_state(), AIState::Capturing);
    assert_ne!(captor.targeting.target, Some(building_id));

    // Queue capture research from barracks.
    game_logic.queue_command(GameCommand {
        command_type: CommandType::QueueUpgrade {
            upgrade_name: UPGRADE_INFANTRY_CAPTURE.to_string(),
        },
        player_id: 0,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![barracks_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let player = game_logic.get_player(0).expect("player");
    assert!(
        player.has_queued_upgrade(UPGRADE_INFANTRY_CAPTURE),
        "capture upgrade must be queued after QueueUpgrade"
    );
    assert!(
        !player.has_unlocked_upgrade(UPGRADE_INFANTRY_CAPTURE),
        "must not unlock before research completes"
    );
    assert!(
        !game_logic
            .host_upgrades()
            .pending_of_kind(HostUpgradeKind::CaptureBuilding)
            .is_empty(),
        "host residual must record pending Capture research"
    );

    // C++ research advances on the producer's Upgrade.ini BuildTime; one
    // 1/30s frame must not instant-complete 30 seconds of research.
    // ProductionUpdate.cpp:687-702 increments once per logic frame.
    for _ in 0..899 {
        game_logic.update_with_dt(1.0 / 30.0);
    }
    assert!(
        game_logic
            .get_player(0)
            .unwrap()
            .has_queued_upgrade(UPGRADE_INFANTRY_CAPTURE)
    );
    assert!(
        !game_logic
            .get_player(0)
            .unwrap()
            .has_unlocked_upgrade(UPGRADE_INFANTRY_CAPTURE)
    );
    game_logic.update_with_dt(1.0 / 30.0);

    let player = game_logic.get_player(0).expect("player after complete");
    assert!(
        !player.has_queued_upgrade(UPGRADE_INFANTRY_CAPTURE),
        "queue must clear on complete"
    );
    assert!(
        player.has_unlocked_upgrade(UPGRADE_INFANTRY_CAPTURE),
        "player unlock flag must be set"
    );
    assert!(
        !game_logic
            .host_upgrades()
            .completed_of_kind(HostUpgradeKind::CaptureBuilding)
            .is_empty(),
        "registry must record Capture complete"
    );

    // Infantry should carry upgrade tag after complete.
    let captor = game_logic.host_object(captor_id).expect("captor tagged");
    assert!(
        captor.has_upgrade_tag(UPGRADE_INFANTRY_CAPTURE),
        "captor must receive capture upgrade tag"
    );

    // The unpaused capture special keeps its authored ctor ReloadTime
    // (retail RangerCaptureBuilding reload = 15000ms); the research window
    // above lets it elapse — model that with the C++ setReadyFrame(0)
    // residual so the power is ready for the final command.
    game_logic
        .host_object_mut(captor_id)
        .expect("captor ready")
        .set_special_power_ready_seconds(
            &crate::command_system::SpecialPowerType::RangerCaptureBuilding,
            0.0,
        );

    // The research window's vision pass does not retain the captor's
    // Register the captor's maintained sight of the target the way the live
    // vision pass would (fixture style of scripts_and_capture.rs:2392).
    {
        // The capturing world's own ShroudManager (the one the FOW gate reads).
        let mut shroud = game_logic.services.world_services.shroud().lock().expect("shroud");
        shroud.set_host_object_shroud_status(
            0,
            building_id.0,
            generals_sim::object::ObjectShroudStatus::Clear,
        );
        shroud.mark_host_object_seen(0, building_id.0);
    }

    // Ability now available.
    game_logic.queue_command(GameCommand {
        command_type: CommandType::CaptureBuilding {
            target_id: building_id,
        },
        player_id: 0,
        command_id: 3,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![captor_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let captor = game_logic
        .host_object(captor_id)
        .expect("captor after unlock");
    assert_eq!(
        captor.ai_state(),
        AIState::Capturing,
        "CaptureBuilding must work after research complete"
    );
    assert_eq!(captor.targeting.target, Some(building_id));

    // C++ SpecialAbilityUpdate performs the authored unpack and preparation
    // phases before it defects the target; click acceptance is not a capture.
    use crate::game_logic::CaptureChannelPhase;
    let assert_channel = |logic: &GameLogic, phase, target_team| {
        assert_eq!(
            logic
                .host_object(captor_id)
                .unwrap()
                .abilities.interactions.capture_channel
                .map(|c| c.phase),
            Some(phase),
        );
        assert_eq!(logic.host_object(building_id).unwrap().team, target_team);
    };
    game_logic.update_with_dt(1.0 / 30.0);
    {
        let captor = game_logic.host_object(captor_id).unwrap();
        assert_eq!(
            captor.abilities.interactions.capture_channel.unwrap().phase,
            CaptureChannelPhase::Unpacking
        );
        assert!(
            !captor.host_ai_is_moving(),
            "capture must clear its approach locomotor goal"
        );
        assert!(captor.movement.path.is_empty());
    }
    for _ in 0..89 {
        game_logic.update_with_dt(1.0 / 30.0);
    }
    assert_channel(&game_logic, CaptureChannelPhase::Unpacking, Team::GLA);
    game_logic.update_with_dt(1.0 / 30.0);
    assert_channel(&game_logic, CaptureChannelPhase::Preparing, Team::GLA);
    for _ in 0..599 {
        game_logic.update_with_dt(1.0 / 30.0);
    }
    assert_channel(&game_logic, CaptureChannelPhase::Preparing, Team::GLA);
    game_logic.update_with_dt(1.0 / 30.0);
    assert_channel(&game_logic, CaptureChannelPhase::Packing, Team::USA);

    let building = game_logic
        .host_object(building_id)
        .expect("building after capture");
    assert_eq!(
        building.team,
        Team::USA,
        "CaptureBuilding must transfer ownership after its authored channel"
    );
    let captor = game_logic
        .host_object(captor_id)
        .expect("captor after capture complete");
    assert_eq!(captor.ai_state(), AIState::Capturing);
    for _ in 0..59 {
        game_logic.update_with_dt(1.0 / 30.0);
    }
    assert_channel(&game_logic, CaptureChannelPhase::Packing, Team::USA);
    game_logic.update_with_dt(1.0 / 30.0);
    let captor = game_logic
        .host_object(captor_id)
        .expect("captor after capture packing");
    assert_eq!(captor.ai_state(), AIState::Idle);
    assert!(captor.targeting.target.is_none());
}

fn issue_zero_unpack_capture(
    preparation_ms: Option<u32>,
) -> (
    GameLogic,
    crate::game_logic::ObjectId,
    crate::game_logic::ObjectId,
) {
    use crate::command_system::{CommandType, GameCommand, SpecialPowerType};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", false));
    // Object::defect requires the target's admitted controller/default team.
    ensure_test_player_for_team(&mut logic, Team::GLA);
    ensure_test_infantry_template(&mut logic);
    ensure_test_structure_template(&mut logic);
    let ability = &mut logic
        .definitions
        .templates
        .get_mut("TestInfantry")
        .unwrap()
        .capture;
    ability.unpack_time_ms = Some(0);
    ability.preparation_time_ms = preparation_ms;
    // Already in range: the target authors its footprint (C++ ThingTemplate
    // default geometry is a radius-1 sphere).  Edge distance 12 - 1 - 10 = 1
    // is within StartAbilityRange 5 and the LOS iterate range
    // 5 - PATHFIND_CELL_SIZE_F/4 = 2.5 (SpecialAbilityUpdate.cpp).
    logic
        .definitions
        .templates
        .get_mut("TestBuilding")
        .unwrap()
        .geometry
        .geometry_info = crate::game_logic::HostGeometryInfo {
        geom_type: crate::game_logic::HostGeometryType::Cylinder,
        is_small: false,
        height: 20.0,
        major_radius: 10.0,
        minor_radius: 10.0,
        authored: true,
    };
    let captor_id = logic
        .create_object_for_player("TestInfantry", 0, Vec3::new(12.0, 0.0, 0.0))
        .unwrap();
    let target_id = logic
        .create_object("TestBuilding", Team::GLA, Vec3::ZERO)
        .unwrap();
    logic
        .host_object_mut(captor_id)
        .unwrap()
        .set_special_power_ready_seconds(&SpecialPowerType::RangerCaptureBuilding, 0.0);
    logic.queue_command(GameCommand {
        command_type: CommandType::CaptureBuilding { target_id },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![captor_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    logic.process_commands();
    assert_eq!(
        logic.host_object(captor_id).unwrap().ai_state(),
        AIState::Capturing
    );
    (logic, captor_id, target_id)
}

#[test]
fn capture_distinguishes_missing_preparation_from_an_authored_instant_trigger() {
    use crate::game_logic::CaptureChannelPhase;
    let (mut instant, captor, building) = issue_zero_unpack_capture(Some(0));
    let (mut incomplete, other_captor, other_building) = issue_zero_unpack_capture(None);
    assert_eq!((captor, building), (other_captor, other_building));

    instant.update_ai(&[captor], 1.0 / 30.0).unwrap();
    incomplete.update_ai(&[captor], 1.0 / 30.0).unwrap();

    assert_eq!(instant.host_object(building).unwrap().team, Team::USA);
    let channel = instant
        .host_object(captor)
        .unwrap()
        .abilities
        .interactions
        .capture_channel;
    assert_eq!(channel.unwrap().phase, CaptureChannelPhase::Packing);
    assert_eq!(incomplete.host_object(building).unwrap().team, Team::GLA);
    let rejected = incomplete.host_object(captor).unwrap();
    assert_eq!(rejected.ai_state(), AIState::Idle);
    assert!(rejected.abilities.interactions.capture_channel.is_none());
    assert!(!rejected.status.using_ability);
}

#[test]
fn zero_unpack_capture_clears_approach_goal_and_survives_preparation() {
    use crate::game_logic::CaptureChannelPhase;

    let (mut logic, captor_id, target_id) = issue_zero_unpack_capture(Some(20_000));
    logic.update_with_dt(1.0 / 30.0);
    let captor = logic.host_object(captor_id).unwrap();
    assert_eq!(
        captor.abilities.interactions.capture_channel.unwrap().phase,
        CaptureChannelPhase::Preparing
    );
    assert!(!captor.host_ai_is_moving());
    assert!(captor.movement.path.is_empty());
    // A stale approach goal used to abort preparation on this next tick.
    for _ in 0..599 {
        logic.update_with_dt(1.0 / 30.0);
    }
    assert_eq!(
        logic
            .host_object(captor_id)
            .unwrap()
            .abilities.interactions.capture_channel
            .unwrap()
            .phase,
        CaptureChannelPhase::Preparing
    );
    assert_eq!(logic.host_object(target_id).unwrap().team, Team::GLA);
    logic.update_with_dt(1.0 / 30.0);
    assert_eq!(
        logic
            .host_object(captor_id)
            .unwrap()
            .abilities.interactions.capture_channel
            .unwrap()
            .phase,
        CaptureChannelPhase::Packing
    );
    assert_eq!(logic.host_object(target_id).unwrap().team, Team::USA);
}

#[test]
fn capture_building_walk_into_range_transfers_ownership_after_upgrade() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::game_logic::host_upgrades::UPGRADE_INFANTRY_CAPTURE;

    let mut game_logic = GameLogic::new();
    // Object::giveUpgrade does nothing for a missing UpgradeTemplate.
    crate::game_logic::host_upgrade_rules::register_test_upgrade(
        &mut game_logic,
        UPGRADE_INFANTRY_CAPTURE,
        "PLAYER",
        1000,
        30,
    );
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 5000;
    game_logic.add_player(player);
    // Object::defect requires the target's admitted controller/default team.
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    admit_ranger_capture_fixture(&mut game_logic, None, Vec::new());

    // Outside capture range (edge 55 - 1 - 1 = 53 > 5; neither authors
    // Geometry, so both keep the C++ radius-1 sphere) so Capturing must walk in.
    let captor_id = game_logic
        .create_object_for_player(CAPTOR, 0, Vec3::new(55.0, 0.0, 0.0))
        .expect("captor");
    let building_id = game_logic
        .create_object_for_player(CAPTURE_TARGET, 2, Vec3::new(0.0, 0.0, 0.0))
        .expect("building");

    // Unlock the capture ability without research frames: the C++
    // UnpauseSpecialPowerUpgrade residual (grant upgrade + unpause).
    game_logic.apply_upgrade_to_object(captor_id, UPGRADE_INFANTRY_CAPTURE);
    // The unpaused special keeps its authored 15s ctor ReloadTime (retail
    // RangerCaptureBuilding reload, 15000ms) — model it elapsing with the
    // C++ setReadyFrame(0) residual so the power is ready at click time.
    game_logic
        .host_object_mut(captor_id)
        .expect("captor ready")
        .set_special_power_ready_seconds(
            &crate::command_system::SpecialPowerType::RangerCaptureBuilding,
            0.0,
        );

    // C++ canCaptureBuilding FOW gate (ActionManager.cpp:76-102): register
    // the captor's look + refresh its map shroud before issuing capture.
    game_logic
        .services.world_services
        .shroud()
        .lock()
        .expect("shroud")
        .init_shroud_grid(512.0, 512.0);
    game_logic.update_main_crate_vision();

    game_logic.queue_command(GameCommand {
        command_type: CommandType::CaptureBuilding {
            target_id: building_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![captor_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    {
        let captor = game_logic.host_object(captor_id).expect("captor after cmd");
        assert_eq!(captor.ai_state(), AIState::Capturing);
        assert_eq!(captor.targeting.target, Some(building_id));
    }
    {
        let building = game_logic.host_object(building_id).expect("building");
        assert_eq!(
            building.team,
            Team::GLA,
            "must not transfer ownership until in range"
        );
    }

    // Simulate walk + exact capture channel.
    let mut transferred = false;
    for _ in 0..900 {
        game_logic.update();
        if game_logic
            .host_object(building_id)
            .map(|b| b.team == Team::USA)
            .unwrap_or(false)
        {
            transferred = true;
            break;
        }
    }

    assert!(
        transferred,
        "upgraded infantry must walk into range and complete the capture channel"
    );
    let captor = game_logic
        .host_object(captor_id)
        .expect("captor after transfer");
    assert_eq!(captor.ai_state(), AIState::Capturing);
    game_logic
        .update_ai(&[captor_id, building_id], 2.0)
        .expect("receiving AI operation succeeds");
    let captor = game_logic
        .host_object(captor_id)
        .expect("captor after capture packing");
    assert_eq!(captor.ai_state(), AIState::Idle);
    assert!(captor.targeting.target.is_none());
}
