//! Behavior suite extracted from `combat_particles_and_economy`.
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

const CAPTOR: &str = "AuthoredRangerCaptor";
const CAPTURE_TARGET: &str = "AuthoredCaptureTarget";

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
            .map(|b| b.building_data.is_some() && b.is_constructed())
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
        .world_services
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
    assert_ne!(captor.target, Some(building_id));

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
        let mut shroud = game_logic.world_services.shroud().lock().expect("shroud");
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
    assert_eq!(captor.target, Some(building_id));

    // C++ SpecialAbilityUpdate performs the authored unpack and preparation
    // phases before it defects the target; click acceptance is not a capture.
    use crate::game_logic::CaptureChannelPhase;
    let assert_channel = |logic: &GameLogic, phase, target_team| {
        assert_eq!(
            logic
                .host_object(captor_id)
                .unwrap()
                .capture_channel
                .map(|c| c.phase),
            Some(phase),
        );
        assert_eq!(logic.host_object(building_id).unwrap().team, target_team);
    };
    game_logic.update_with_dt(1.0 / 30.0);
    {
        let captor = game_logic.host_object(captor_id).unwrap();
        assert_eq!(
            captor.capture_channel.unwrap().phase,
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
    assert!(captor.target.is_none());
}

#[test]
fn zero_unpack_capture_clears_approach_goal_and_survives_preparation() {
    use crate::command_system::{CommandType, GameCommand, SpecialPowerType};
    use crate::game_logic::CaptureChannelPhase;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", false));
    // Object::defect requires the target's admitted controller/default team.
    ensure_test_player_for_team(&mut logic, Team::GLA);
    ensure_test_infantry_template(&mut logic);
    ensure_test_structure_template(&mut logic);
    logic
        .templates
        .get_mut("TestInfantry")
        .unwrap()
        .capture_unpack_time_ms = Some(0);
    // Already in range: the target authors its footprint (C++ ThingTemplate
    // default geometry is a radius-1 sphere).  Edge distance 12 - 1 - 10 = 1
    // is within StartAbilityRange 5 and the LOS iterate range
    // 5 - PATHFIND_CELL_SIZE_F/4 = 2.5 (SpecialAbilityUpdate.cpp).
    logic.templates.get_mut("TestBuilding").unwrap().geometry_info =
        crate::game_logic::HostGeometryInfo {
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
    logic.update_with_dt(1.0 / 30.0);
    let captor = logic.host_object(captor_id).unwrap();
    assert_eq!(
        captor.capture_channel.unwrap().phase,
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
            .capture_channel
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
            .capture_channel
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
        .world_services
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
        assert_eq!(captor.target, Some(building_id));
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
    assert!(captor.target.is_none());
}

#[test]
fn supply_lines_upgrade_queue_complete_tags_supply_center() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::game_logic::host_upgrades::{HostUpgradeKind, UPGRADE_AMERICA_SUPPLY_LINES};

    let mut game_logic = GameLogic::new();
    // Supply explicit rules so another fixture's catalog cannot change this
    // C++ ProductionUpdate completion boundary.
    crate::game_logic::host_upgrade_rules::register_test_upgrade(
        &mut game_logic,
        UPGRADE_AMERICA_SUPPLY_LINES,
        "PLAYER",
        800,
        30,
    );
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 5000;
    game_logic.add_player(player);

    let mut supply = ThingTemplate::new("AmericaSupplyCenter");
    supply
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::SupplyCenter)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    game_logic
        .templates
        .insert("AmericaSupplyCenter".to_string(), supply);

    let producer_id = game_logic
        .create_object("AmericaSupplyCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("supply center");

    game_logic.queue_command(GameCommand {
        command_type: CommandType::QueueUpgrade {
            upgrade_name: UPGRADE_AMERICA_SUPPLY_LINES.to_string(),
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![producer_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    assert!(
        !game_logic
            .host_upgrades()
            .pending_of_kind(HostUpgradeKind::SupplyLines)
            .is_empty()
    );
    // ProductionUpdate.cpp:687-702 increments once per logic frame.
    for _ in 0..899 {
        game_logic.update_with_dt(1.0 / 30.0);
    }
    assert!(
        game_logic
            .get_player(0)
            .unwrap()
            .has_queued_upgrade(UPGRADE_AMERICA_SUPPLY_LINES)
    );
    assert!(
        !game_logic
            .get_player(0)
            .unwrap()
            .has_unlocked_upgrade(UPGRADE_AMERICA_SUPPLY_LINES)
    );
    game_logic.update_with_dt(1.0 / 30.0);

    assert!(
        game_logic
            .get_player(0)
            .unwrap()
            .has_unlocked_upgrade(UPGRADE_AMERICA_SUPPLY_LINES)
    );
    assert!(
        !game_logic
            .host_upgrades()
            .completed_of_kind(HostUpgradeKind::SupplyLines)
            .is_empty()
    );
    let sc = game_logic.host_object(producer_id).expect("sc after");
    assert!(
        sc.has_upgrade_tag(UPGRADE_AMERICA_SUPPLY_LINES),
        "Supply Lines must tag the supply center"
    );
}

#[test]
fn black_market_cash_increases_over_frames() {
    use crate::game_logic::host_black_market::{
        BLACK_MARKET_DEPOSIT_AMOUNT, BLACK_MARKET_DEPOSIT_INTERVAL_FRAMES,
    };

    fn run_with_market(with_market: bool) -> (u32, u32, u32) {
        let mut game_logic = GameLogic::new();
        let mut player = Player::new(0, Team::GLA, "GLA", true);
        player.resources.supplies = 1000;
        game_logic.add_player(player);

        if with_market {
            let mut market = ThingTemplate::new("GLABlackMarket");
            market
                .add_kind_of(KindOf::Structure)
                .add_kind_of(KindOf::FSBlackMarket)
                .add_kind_of(KindOf::Selectable)
                .set_health(500.0)
                .set_cost(2500, 0);
            game_logic
                .templates
                .insert("GLABlackMarket".to_string(), market);

            let market_id = game_logic
                .create_object("GLABlackMarket", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
                .expect("black market");
            assert!(
                game_logic
                    .host_object(market_id)
                    .map(|o| o.is_constructed() && o.is_alive())
                    .unwrap_or(false),
                "market must be alive and constructed"
            );
        }

        let cash_before = game_logic.get_player(0).unwrap().resources.supplies;
        // First deposit schedules at frame 0 → due at frame 60.
        // update_simulation sees frame N then frame becomes N+1, so need 61 steps
        // to observe frame==60. Run two full intervals for multi-deposit honesty.
        let steps = (BLACK_MARKET_DEPOSIT_INTERVAL_FRAMES as usize) * 2 + 5;
        for _ in 0..steps {
            game_logic.update();
        }
        let cash_after = game_logic.get_player(0).unwrap().resources.supplies;
        let gained = cash_after.saturating_sub(cash_before);
        let residual_cash = game_logic.black_market_cash_total();
        let residual_deposits = game_logic.black_market_deposits();
        (gained, residual_cash, residual_deposits)
    }

    let (without_gained, without_residual, without_deposits) = run_with_market(false);
    let (with_gained, with_residual, with_deposits) = run_with_market(true);

    // Fail-closed: no market → no residual Black Market credits.
    assert_eq!(without_residual, 0);
    assert_eq!(without_deposits, 0);

    // With market: at least two residual deposits over ~2 intervals.
    assert!(
        with_deposits >= 2,
        "expected ≥2 residual deposits over 2 intervals (got {with_deposits})"
    );
    assert_eq!(
        with_residual,
        with_deposits.saturating_mul(BLACK_MARKET_DEPOSIT_AMOUNT),
        "residual cash must equal deposits × deposit amount"
    );
    assert!(
        with_gained > without_gained,
        "cash gain with market ({with_gained}) must exceed without ({without_gained})"
    );
    // Residual-only delta must match market credits (base $5/s passive is shared).
    let residual_delta = with_gained.saturating_sub(without_gained);
    assert_eq!(
        residual_delta, with_residual,
        "extra cash with market must equal residual AutoDeposit total \
         (with={with_gained}, without={without_gained}, residual={with_residual})"
    );
    assert!(
        with_residual >= BLACK_MARKET_DEPOSIT_AMOUNT,
        "must credit at least one deposit amount"
    );
}

#[test]
fn black_market_skips_under_construction() {
    use crate::game_logic::host_black_market::BLACK_MARKET_DEPOSIT_INTERVAL_FRAMES;

    let mut game_logic = GameLogic::new();
    let mut player = Player::new(0, Team::GLA, "GLA", true);
    player.resources.supplies = 1000;
    game_logic.add_player(player);

    let mut market = ThingTemplate::new("GLABlackMarket");
    market
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBlackMarket)
        .set_health(500.0);
    game_logic
        .templates
        .insert("GLABlackMarket".to_string(), market);

    let market_id = game_logic
        .create_object_under_construction("GLABlackMarket", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("under-construction market").expect("ObjectId");
    assert!(
        game_logic
            .host_object(market_id)
            .map(|o| !o.is_constructed())
            .unwrap_or(false),
        "market must start under construction"
    );

    for _ in 0..(BLACK_MARKET_DEPOSIT_INTERVAL_FRAMES as usize + 10) {
        game_logic.update();
    }

    assert_eq!(
        game_logic.black_market_cash_total(),
        0,
        "under-construction market must not residual-deposit"
    );
    assert_eq!(game_logic.black_market_deposits(), 0);
}

#[test]
fn black_market_skips_fake_market() {
    use crate::game_logic::host_black_market::BLACK_MARKET_DEPOSIT_INTERVAL_FRAMES;

    let mut game_logic = GameLogic::new();
    let mut player = Player::new(0, Team::GLA, "GLA", true);
    player.resources.supplies = 1000;
    game_logic.add_player(player);

    let mut fake = ThingTemplate::new("FakeGLABlackMarket");
    fake.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBlackMarket)
        .add_kind_of(KindOf::FSFake)
        .set_health(500.0);
    game_logic
        .templates
        .insert("FakeGLABlackMarket".to_string(), fake);

    let _id = game_logic
        .create_object("FakeGLABlackMarket", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("fake market");

    for _ in 0..(BLACK_MARKET_DEPOSIT_INTERVAL_FRAMES as usize + 10) {
        game_logic.update();
    }

    assert_eq!(
        game_logic.black_market_cash_total(),
        0,
        "Fake market ActualMoney=No must not residual-deposit cash"
    );
    assert_eq!(game_logic.black_market_deposits(), 0);
}

#[test]
fn authored_auto_deposit_module_controls_market_and_derrick_income() {
    let mut world = GameLogic::new();
    world
        .admit_object_ini_sources([(
            "authored-auto-deposit.ini".into(),
            "Object GLABlackMarket\nKindOf = STRUCTURE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = AutoDepositUpdate DepositTag\nDepositTiming = 1000\nDepositAmount = 30\nInitialCaptureBonus = 0\nActualMoney = Yes\nUpgradedBoost = UpgradeType:Upgrade_AmericaSupplyLines Boost:7\nEnd\nEnd\n\
             Object FakeGLABlackMarket\nKindOf = STRUCTURE FS_FAKE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = AutoDepositUpdate DepositTag\nDepositTiming = 1000\nDepositAmount = 30\nInitialCaptureBonus = 0\nActualMoney = Yes\nUpgradedBoost = UpgradeType:Upgrade_AmericaSupplyLines Boost:7\nEnd\nEnd\n\
             Object TestOilDerrick\nKindOf = STRUCTURE TECH_BUILDING\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = AutoDepositUpdate DepositTag\nDepositTiming = 1000\nDepositAmount = 50\nInitialCaptureBonus = 123\nActualMoney = Yes\nUpgradedBoost = UpgradeType:Upgrade_AmericaSupplyLines Boost:9\nEnd\nEnd\n"
                .into(),
        )])
        .unwrap();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 0;
    player.add_completed_upgrade(crate::game_logic::host_upgrades::UPGRADE_AMERICA_SUPPLY_LINES);
    world.add_player(player);
    world
        .create_object_for_player("GLABlackMarket", 0, Vec3::ZERO)
        .unwrap();
    world
        .create_object_for_player("FakeGLABlackMarket", 0, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    world
        .create_object_for_player("TestOilDerrick", 0, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();

    world.set_current_frame(0);
    world.update_black_market_deposits();
    world.update_oil_derrick_deposits();
    assert_eq!(
        world.get_player(0).unwrap().resources.supplies,
        123,
        "the first ownership edge uses authored InitialCaptureBonus"
    );

    world.set_current_frame(29);
    world.update_black_market_deposits();
    world.update_oil_derrick_deposits();
    assert_eq!(world.get_player(0).unwrap().resources.supplies, 123);

    world.set_current_frame(30);
    world.update_black_market_deposits();
    world.update_oil_derrick_deposits();
    assert_eq!(
        world.black_market_cash_total(),
        74,
        "both markets use DepositAmount 30 + authored boost 7; ActualMoney=Yes overrides the fake-name heuristic"
    );
    assert_eq!(world.oil_derrick_cash_total(), 59);
    assert_eq!(world.get_player(0).unwrap().resources.supplies, 256);

    // ScriptActions::doSetDrawIconUIMode suppresses new labels, without
    // erasing existing ones or changing deposits and their cadence.
    let counts = |world: &GameLogic| (
        world.black_markets().floating_texts_total(),
        world.oil_derricks().floating_texts_total(),
    );
    let before = counts(&world);
    world.set_draw_icon_ui(false);
    world.set_current_frame(60);
    world.update_black_market_deposits();
    world.update_oil_derrick_deposits();
    assert_eq!(counts(&world), before);
    assert_eq!(world.get_player(0).unwrap().resources.supplies, 389);
    world.set_draw_icon_ui(true);
    world.set_current_frame(90);
    world.update_black_market_deposits();
    world.update_oil_derrick_deposits();
    assert_eq!(counts(&world), (before.0 + 2, before.1 + 1));
    assert_eq!(world.get_player(0).unwrap().resources.supplies, 522);
}

#[test]
fn accepted_gather_event_contains_only_executor_accepted_carriers() {
    use crate::command_system::{CommandType, GameCommand, ModifierKeys};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_dozer_template(&mut game_logic);

    let mut harvester = ThingTemplate::new("TestHarvester");
    harvester
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Harvester)
        .set_health(300.0);
    game_logic
        .templates
        .insert("TestHarvester".to_string(), harvester);

    let mut resource = ThingTemplate::new("TestGatherSupply");
    resource
        .add_kind_of(KindOf::Harvestable)
        .add_kind_of(KindOf::Resource)
        .set_health(100.0);
    game_logic
        .templates
        .insert("TestGatherSupply".to_string(), resource);

    let harvester_id = game_logic
        .create_object("TestHarvester", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("harvester");
    let dozer_id = game_logic
        .create_object("TestDozer", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("dozer");
    let target_id = game_logic
        .create_object("TestGatherSupply", Team::Neutral, Vec3::new(20.0, 0.0, 0.0))
        .expect("resource target");
    let issued_at = std::time::SystemTime::now();

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Gather { target_id },
        player_id: 0,
        command_id: 97,
        timestamp: issued_at.clone(),
        selected_units: vec![harvester_id, dozer_id],
        modifier_keys: ModifierKeys::default(),
    });
    game_logic.process_commands();

    let accepted = game_logic.take_accepted_gather_commands();
    assert_eq!(accepted.len(), 1, "Gather must be accepted exactly once");
    let event = &accepted[0];
    assert_eq!(event.command_id, 97);
    assert_eq!(event.issued_at, issued_at);
    assert_eq!(event.player_id, 0);
    assert_eq!(event.target_id, target_id);
    assert_eq!(
        event.carrier_ids,
        vec![harvester_id],
        "only the local selected Harvester with an accepted Gather path may be tracked"
    );
}

#[test]
fn retail_harvesters_parse_and_accept_gather_through_live_command_authority() {
    use crate::assets::ini_parser::IniParser;
    use crate::command_system::{
        CommandSystem, CommandType, ModifierKeys, MouseButton, MouseCommandContext,
        PresentationSelectedUnitHint, PresentationTargetHint,
    };
    use crate::presentation_frame::PresentationFrame;
    use game_engine::common::system::archive_file_system::ArchiveFileSystem;
    use std::io::Read;

    let Some(install) = crate::map_frame_scenario::find_lone_eagle_retail_install() else {
        eprintln!("retail INI archives unavailable");
        return;
    };
    let mut archive = ArchiveFileSystem::new();
    archive.add_search_path(&install);
    archive.init().expect("mount retail archives");
    let mut read_source = |path: &str| {
        let mut bytes = Vec::new();
        archive
            .open_file(path, 0)
            .and_then(|mut source| source.read_to_end(&mut bytes))
            .unwrap_or_else(|error| panic!("read mounted retail Object INI {path}: {error}"));
        String::from_utf8_lossy(&bytes).into_owned()
    };

    fn selected_object_source(text: &str, name: &str) -> String {
        let lines = text.lines().collect::<Vec<_>>();
        let header = |line: &str| {
            let mut words = line.split(';').next().unwrap_or("").split_whitespace();
            let kind = words.next()?;
            let name = words.next()?;
            (["Object", "ChildObject", "ObjectReskin"].contains(&kind) && name != "=")
                .then_some(name.to_string())
        };
        let start = lines
            .iter()
            .position(|line| header(line).as_deref() == Some(name))
            .expect("actual retail Object declaration");
        let end = (start + 1..lines.len())
            .find(|&index| header(lines[index]).is_some())
            .unwrap_or(lines.len());
        format!("{}\n", lines[start..end].join("\n"))
    }

    fn retail_definition(
        source_path: &str,
        contents: &str,
        object_name: &str,
    ) -> (crate::assets::ObjectDefinition, String) {
        let mut parser = IniParser::new();
        parser
            .parse_ini_content(contents, source_path)
            .unwrap_or_else(|error| panic!("parse retail Object INI {source_path}: {error}"));
        let definition = parser
            .get_definition(object_name)
            .cloned()
            .unwrap_or_else(|| panic!("{object_name} missing from {source_path}"));
        (definition, selected_object_source(contents, object_name))
    }

    let cases = [
        (
            "AmericaVehicleChinook",
            "Data/INI/Object/AmericaAir.ini",
            Team::USA,
            0,
        ),
        (
            "ChinaVehicleSupplyTruck",
            "Data/INI/Object/ChinaVehicle.ini",
            Team::China,
            1,
        ),
    ];

    let buildings = read_source("Data/INI/Object/FactionBuilding.ini");
    for (object_name, source_path, team, player_id) in cases {
        let (definition, source) =
            retail_definition(source_path, &read_source(source_path), object_name);
        let template =
            GameLogic::build_template_from_object_definition(object_name, &definition, None);
        assert!(
            template.is_kind_of(KindOf::Harvester),
            "{object_name} must preserve its retail HARVESTER capability"
        );
        assert!(
            !template.is_kind_of(KindOf::Resource) && !template.is_kind_of(KindOf::Harvestable),
            "{object_name} is a collector, not a harvestable supply source"
        );
        assert!(
            !template.is_kind_of(KindOf::Structure),
            "{object_name} must retain its authored movable classification rather than a name-based fallback structure"
        );

        // Real collector prerequisites remain real content even though this
        // fixture is testing Gather, not producing either collector.
        let mut sources = vec![(source_path.into(), source)];
        // Preserve the selected declarations' actual FactionBuilding order.
        for name in [
            "AmericaPowerPlant",
            "ChinaPowerPlant",
            "AmericaSupplyCenter",
            "ChinaSupplyCenter",
        ] {
            sources.push((
                format!("FactionBuilding.ini:{name}"),
                selected_object_source(&buildings, name),
            ));
        }
        sources.push(("gather-resource-fixture.ini".into(), "Object RetailGatherSupply\nKindOf = SUPPLY_SOURCE\nBody = ActiveBody SupplyBody\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n".into()));
        let mut game_logic = GameLogic::new();
        game_logic
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources(sources).unwrap(),
            )
            .unwrap();
        ensure_test_player_for_team(&mut game_logic, team);

        let collector_id = game_logic
            .create_object(object_name, team, Vec3::ZERO)
            .unwrap_or_else(|| panic!("spawn retail collector {object_name}"));
        let collector_object = game_logic
            .host_object(collector_id)
            .expect("spawned retail collector must be live");
        assert!(
            collector_object.is_resource_collector()
                && collector_object.can_move()
                && collector_object.team == team,
            "{object_name} must be a live, movable local HARVESTER before Gather authority"
        );
        assert_eq!(
            game_logic.player_team(player_id),
            Some(team),
            "{object_name} Gather must use its real local player/team"
        );
        let target_id = game_logic
            .create_object(
                "RetailGatherSupply",
                Team::Neutral,
                Vec3::new(20.0, 0.0, 0.0),
            )
            .expect("spawn gather supply");

        // A ground supply truck must use the same path authority as a normal
        // Gather order.  Keep this explicit: aircraft bypass the ground grid,
        // so China would otherwise leave a hidden path regression untested.
        let start_cell = game_logic.pathfinding_system.grid.world_to_grid(Vec3::ZERO);
        let supply_cell = game_logic
            .pathfinding_system
            .grid
            .world_to_grid(Vec3::new(20.0, 0.0, 0.0));
        let direct_ground_path = ({
            let ground_owner = game_logic.world_services.terrain();
            let ground_loan = crate::read_or_recover(ground_owner);
            let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                ground_loan.geometry(),
                game_logic.map_loaded,
                game_logic.terrain.as_ref(),
                &game_logic.pathfinding_system.grid,
            );
            game_logic.pathfinding_system.find_path_ex(
                Vec3::ZERO,
                Vec3::new(20.0, 0.0, 0.0),
                game_logic.objects.read(),
                false,
                Some(collector_id),
                &ground_source,
            )
        });
        assert!(
            direct_ground_path.is_some(),
            "{object_name} ground grid path absent: origin={:?} size={}x{} start={start_cell:?} blocked={} static={} goal={supply_cell:?} blocked={} static={}",
            game_logic.pathfinding_system.grid.origin(),
            game_logic.pathfinding_system.grid.width(),
            game_logic.pathfinding_system.grid.height(),
            game_logic.pathfinding_system.grid.is_blocked(start_cell),
            game_logic
                .pathfinding_system
                .grid
                .is_static_blocked(start_cell),
            game_logic.pathfinding_system.grid.is_blocked(supply_cell),
            game_logic
                .pathfinding_system
                .grid
                .is_static_blocked(supply_cell),
        );
        assert!(
            game_logic.assign_unit_path_for_test(collector_id, Vec3::new(20.0, 0.0, 0.0), &[]),
            "{object_name} must have a valid authoritative path to the supply source"
        );
        assert!(
            game_logic
                .unit_command_stop(collector_id)
                .expect("checked Stop operation"),
            "path probe must leave {object_name} ready for the real Gather order"
        );

        // The visible game path freezes capability into the presentation frame
        // before classifying the right click.  Prove the parsed capability
        // survives that boundary rather than injecting a Gather command.
        let frame = PresentationFrame::try_build_from_logic(&mut game_logic, player_id).unwrap();
        let collector = frame
            .objects
            .iter()
            .find(|object| object.id == collector_id)
            .expect("local collector in presentation frame");
        assert!(
            PresentationFrame::object_has_kind(collector, KindOf::Harvester),
            "{object_name} HARVESTER must reach the presentation freeze"
        );

        let context = MouseCommandContext {
            world_position: Vec3::new(20.0, 0.0, 0.0),
            target_object: Some(target_id),
            target_presentation: Some(PresentationTargetHint {
                id: target_id,
                is_alive: true,
                is_structure: false,
                is_resource: true,
                under_construction: false,
                sold: false,
                team: Team::Neutral,
                is_enemy_of_local: false,
                is_neutral: true,
                template_name: "RetailGatherSupply".to_string(),
                can_be_entered: false,
                enter_available_capacity: 0,
                enter_uses_transport_slots: false,
                enter_requires_infantry: false,
                enter_forbids_aircraft: false,
                pilot_promotion_target_owner: None,
                enter_disabled_subdued: false,
                enter_is_rider_change: false,
                rider_change_allowed_templates: Vec::new(),
                is_damaged: false,
                is_friendly_of_local: false,
                provides_vehicle_repair: false,
                provides_aircraft_repair: false,
                provides_heal: false,
                can_provide_service: true,
                dock_kind: crate::game_logic::DockKind::None,
                dock_controller_is_local: false,
                stored_supplies: 0,
                has_authored_supply: false,
                capturable: false,
                immune_to_capture: false,
                capture_garrisonable: false,
                capture_nonstealthed_garrison_count: 0,
                capture_friendly_garrison_count: 0,
                capture_target_effectively_stealthed: false,
                is_crate: false,
                is_salvage_crate: false,
                is_vehicle: false,
                is_aircraft: false,
                is_drone: false,
                is_carbomb: false,
                is_unmanned: false,
                is_mine: false,

                authors_carbomb_weapon_set: false,
            }),
            selected_presentation: vec![PresentationSelectedUnitHint {
                id: collector_id,
                pilot_promotion_source_owner: None,
                reject_unmanned: false,
                is_alive: true,
                // Keep legacy Worker false: Gather must depend only on the
                // authored Harvester capability frozen above.
                is_resource_collector: true,
                is_worker: false,
                can_attack: false,
                can_move: collector.is_mobile,
                can_request_service: true,
                can_capture: false,
                template_name: object_name.to_string(),
                can_repair: false,
                is_damaged: false,
                is_vehicle: true,
                is_aircraft: collector.object_type
                    == crate::presentation_frame::PresentationObjectType::Aircraft,
                is_above_terrain: false,
                is_infantry: false,
                transport_slot_count: 0,
                stored_supplies: 0,
                has_authored_supply: false,
                is_controlled_by_local: true,
                capture_power: crate::game_logic::CapturePowerKind::None,
                authors_hijacked_vehicle_crate_collide: false,
                capture_power_ready: false,
                is_salvager: false,
                can_override_special_power_destination: false,
            }],
            presentation_box_select_units: Vec::new(),
            presentation_select_similar_units: Vec::new(),
            screen_position: glam::Vec2::ZERO,
            viewport_size: None,
            world_min: None,
            world_max: None,
            mouse_button: MouseButton::Right,
            modifier_keys: ModifierKeys::default(),
            is_drag: false,
            drag_start: None,
            drag_end: None,
            drag_start_world: None,
            drag_end_world: None,
        };

        let mut commands = CommandSystem::new();
        let command = commands
            .process_mouse_input(&context, &[collector_id], player_id, Some(&game_logic))
            .expect("presentation-frozen RMB must produce a command");
        assert!(
            matches!(&command.command_type, CommandType::Gather { target_id: id } if *id == target_id),
            "{object_name} right click must classify as Gather"
        );

        // This is the real GameLogic command authority, not a fabricated
        // successful result.  Its accepted carrier event feeds the physical
        // input provenance latch in Main.
        game_logic.queue_command(command);
        game_logic.process_commands();
        let accepted = game_logic.take_accepted_gather_commands();
        let collector_after = game_logic
            .host_object(collector_id)
            .expect("collector remains live after Gather command");
        assert_eq!(
            accepted.len(),
            1,
            "{object_name} Gather acceptance (state={:?}, path={:?}, target={:?})",
            collector_after.ai_state(),
            collector_after.movement.path,
            collector_after.target,
        );
        assert_eq!(accepted[0].carrier_ids, vec![collector_id]);
        assert_eq!(accepted[0].player_id, player_id);
        assert_eq!(accepted[0].target_id, target_id);
    }
}

#[test]
fn supply_lines_drop_off_yields_more_cash_than_without() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::game_logic::host_supply_gather::REGULAR_CHINOOK_UPGRADED_SUPPLY_BOOST;
    use crate::game_logic::host_upgrades::{HostUpgradeKind, UPGRADE_AMERICA_SUPPLY_LINES};
    use crate::game_logic::object::AIState;

    fn run_one_drop_off(with_supply_lines: bool) -> (u32, u32, u32, bool) {
        let mut game_logic = GameLogic::new();
        crate::game_logic::host_upgrade_rules::register_test_upgrade(
            &mut game_logic,
            UPGRADE_AMERICA_SUPPLY_LINES,
            "PLAYER",
            800,
            30,
        );
        let mut player = Player::new(0, Team::USA, "USA", true);
        player.resources.supplies = 1000;
        game_logic.add_player(player);
        // Dock approach queues belong to this newly constructed GameLogic.
        let mut chinook = ThingTemplate::new("AmericaVehicleChinook");
        chinook
            .add_kind_of(KindOf::Harvester)
            .add_kind_of(KindOf::Aircraft)
            .set_health(100.0);
        chinook.supply_truck_metadata = Some(crate::game_logic::SupplyTruckMetadata {
            max_boxes: 8,
            warehouse_scan_distance: 100.0,
            warehouse_delay_frames: 0,
            center_delay_frames: 0,
            upgraded_supply_boost: REGULAR_CHINOOK_UPGRADED_SUPPLY_BOOST,
        });
        game_logic
            .templates
            .insert("AmericaVehicleChinook".to_string(), chinook);

        let mut supply = ThingTemplate::new("AmericaSupplyCenter");
        supply
            .add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::SupplyCenter)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        // C++ AmericaSupplyCenter authors a SupplyCenterDockUpdate module
        // (SupplyCenterDockUpdate.cpp); the host keys dock-approach capacity
        // on the parsed dock kind, so the fixture must author it too.
        supply.dock_kind = crate::game_logic::DockKind::SupplyCenter;
        game_logic
            .templates
            .insert("AmericaSupplyCenter".to_string(), supply);

        let sc_id = game_logic
            .create_object("AmericaSupplyCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
            .expect("supply center");

        if with_supply_lines {
            game_logic.queue_command(GameCommand {
                command_type: CommandType::QueueUpgrade {
                    upgrade_name: UPGRADE_AMERICA_SUPPLY_LINES.to_string(),
                },
                player_id: 0,
                command_id: 1,
                timestamp: std::time::SystemTime::now(),
                selected_units: vec![sc_id],
                modifier_keys: crate::command_system::ModifierKeys::default(),
            });
            game_logic.process_commands();
            // ProductionUpdate.cpp:687-702 increments one construction
            // frame per update; Upgrade.cpp:143 converts 30 seconds to 900
            // frames. The live update API intentionally drops catch-up time.
            for _ in 0..899 {
                game_logic.update_with_dt(1.0 / 30.0);
            }
            let player = game_logic.get_player(0).unwrap();
            assert!(player.has_queued_upgrade(UPGRADE_AMERICA_SUPPLY_LINES));
            assert!(!player.has_unlocked_upgrade(UPGRADE_AMERICA_SUPPLY_LINES));
            game_logic.update_with_dt(1.0 / 30.0);
            assert!(
                !game_logic
                    .get_player(0)
                    .unwrap()
                    .has_queued_upgrade(UPGRADE_AMERICA_SUPPLY_LINES)
            );
            assert!(
                game_logic
                    .get_player(0)
                    .unwrap()
                    .has_unlocked_upgrade(UPGRADE_AMERICA_SUPPLY_LINES),
                "Supply Lines must unlock before boosted deposit"
            );
            assert!(
                !game_logic
                    .host_upgrades()
                    .completed_of_kind(HostUpgradeKind::SupplyLines)
                    .is_empty()
            );
        }

        const BOXES: i32 = 4;
        let chinook_id = game_logic
            .create_object("AmericaVehicleChinook", Team::USA, Vec3::new(0.0, 0.0, 0.0))
            .expect("chinook");
        let frame = game_logic.frame;
        {
            let chinook = game_logic.host_object_mut(chinook_id).expect("chinook mut");
            chinook.set_carried_supply_boxes(BOXES);
            chinook.set_ai_state(
                AIState::ReturningResources,
                frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
        }
        let cargo = BOXES as u32 * game_logic.supply_box_value() as u32;

        let cash_before = game_logic.get_player(0).unwrap().resources.supplies;
        // Frame 1 enters SupplyTruckState::DockingCenter; frame 2 executes the deposit.
        game_logic.update();
        game_logic.update();
        let dropoffs = game_logic.take_supply_dropoff_events();
        assert_eq!(
            dropoffs.len(),
            1,
            "only the real ReturningResources carrier deposit emits an event"
        );
        let dropoff = dropoffs[0];
        assert_eq!(dropoff.carrier_id, chinook_id);
        assert_eq!(dropoff.player_id, 0);
        assert_eq!(
            dropoff.carried_amount, cargo,
            "event reports carried cargo, not passive income or upgrade bonus"
        );
        let cash_after = game_logic.get_player(0).unwrap().resources.supplies;
        let gained = cash_after.saturating_sub(cash_before);
        let bonus = game_logic.supply_lines_bonus_cash_total();
        let upgrade_complete = !game_logic
            .host_upgrades()
            .completed_of_kind(HostUpgradeKind::SupplyLines)
            .is_empty();

        let remaining = game_logic
            .host_object(chinook_id)
            .map(|o| o.carried_supply_boxes())
            .unwrap_or(i32::MAX);
        assert_eq!(remaining, 0, "cargo must clear on drop-off");

        let expected_boost = if with_supply_lines {
            REGULAR_CHINOOK_UPGRADED_SUPPLY_BOOST
        } else {
            0
        };
        assert!(
            gained >= cargo.saturating_add(expected_boost),
            "drop-off cash too low (gained={gained}, cargo={cargo}, boost={expected_boost}, with_supply_lines={with_supply_lines})"
        );
        assert_eq!(bonus, expected_boost);

        // A repeated return command must not turn an empty aircraft into a
        // second payment just because the owner researched Supply Lines.
        assert!(game_logic.unit_command_return_supplies(chinook_id, sc_id));
        game_logic.update();
        game_logic.update();
        assert_eq!(game_logic.get_player(0).unwrap().resources.supplies, cash_after);
        assert_eq!(game_logic.supply_lines_bonus_cash_total(), bonus);
        assert!(game_logic.take_supply_dropoff_events().is_empty());

        let pure_deposit = cargo.saturating_add(bonus);
        (gained, pure_deposit, bonus, upgrade_complete)
    }

    let (without_gained, without_pure, without_bonus, without_upgrade_complete) =
        run_one_drop_off(false);
    let (with_gained, with_pure, with_bonus, with_upgrade_complete) = run_one_drop_off(true);

    assert_eq!(without_bonus, 0, "no economy boost without Supply Lines");
    assert!(
        !without_upgrade_complete,
        "Supply Lines completion must be absent without upgrade research"
    );
    assert_eq!(with_bonus, REGULAR_CHINOOK_UPGRADED_SUPPLY_BOOST);
    assert!(
        with_upgrade_complete,
        "Supply Lines completion must be present after boosted drop-off research"
    );
    assert!(
        with_pure > without_pure,
        "with SupplyLines pure deposit ({with_pure}) must exceed without ({without_pure})"
    );
    assert_eq!(
        with_pure - without_pure,
        REGULAR_CHINOOK_UPGRADED_SUPPLY_BOOST,
        "delta must equal Chinook INI UpgradedSupplyBoost"
    );
    assert!(
        with_gained > without_gained,
        "with SupplyLines frame gain ({with_gained}) must exceed without ({without_gained})"
    );
}

#[test]
fn supply_lines_does_not_boost_non_chinook_collector() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::game_logic::host_upgrades::{HostUpgradeKind, UPGRADE_AMERICA_SUPPLY_LINES};
    use crate::game_logic::object::AIState;

    let mut game_logic = GameLogic::new();
    crate::game_logic::host_upgrade_rules::register_test_upgrade(
        &mut game_logic,
        UPGRADE_AMERICA_SUPPLY_LINES,
        "PLAYER",
        800,
        30,
    );
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 1000;
    game_logic.add_player(player);
    // SupplyCenterDockUpdate.cpp:66-76 requires SupplyTruckAIInterface;
    // a dozer without that interface cannot prove the exclusion contract.
    // SupplyTruckAIUpdate.h:196 returns zero upgraded boost for a truck.
    let mut truck = ThingTemplate::new("ChinaVehicleSupplyTruck");
    truck
        .add_kind_of(KindOf::Harvester)
        .add_kind_of(KindOf::Vehicle)
        .set_health(100.0);
    truck.supply_truck_metadata = Some(crate::game_logic::SupplyTruckMetadata {
        max_boxes: 4,
        warehouse_scan_distance: 700.0,
        warehouse_delay_frames: 0,
        center_delay_frames: 0,
        upgraded_supply_boost: 0,
    });
    game_logic.templates.insert(truck.name.clone(), truck);

    let mut supply = ThingTemplate::new("AmericaSupplyCenter");
    supply
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::SupplyCenter)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    // C++ AmericaSupplyCenter authors SupplyCenterDockUpdate (dock-approach
    // capacity keys on the parsed dock kind) — author it so the truck's
    // drop-off below actually runs instead of failing closed.
    supply.dock_kind = crate::game_logic::DockKind::SupplyCenter;
    game_logic
        .templates
        .insert("AmericaSupplyCenter".to_string(), supply);

    let sc_id = game_logic
        .create_object("AmericaSupplyCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("supply center");
    game_logic.queue_command(GameCommand {
        command_type: CommandType::QueueUpgrade {
            upgrade_name: UPGRADE_AMERICA_SUPPLY_LINES.to_string(),
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![sc_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    for _ in 0..899 {
        game_logic.update_with_dt(1.0 / 30.0);
    }
    let player = game_logic.get_player(0).unwrap();
    assert!(player.has_queued_upgrade(UPGRADE_AMERICA_SUPPLY_LINES));
    assert!(!player.has_unlocked_upgrade(UPGRADE_AMERICA_SUPPLY_LINES));
    game_logic.update_with_dt(1.0 / 30.0);
    let player = game_logic.get_player(0).unwrap();
    assert!(!player.has_queued_upgrade(UPGRADE_AMERICA_SUPPLY_LINES));
    assert!(player.has_unlocked_upgrade(UPGRADE_AMERICA_SUPPLY_LINES));
    assert!(
        !game_logic
            .host_upgrades()
            .completed_of_kind(HostUpgradeKind::SupplyLines)
            .is_empty()
    );

    const CARGO: u32 = 400;
    let truck_id = game_logic
        .create_object_for_player("ChinaVehicleSupplyTruck", 0, Vec3::ZERO)
        .expect("truck");
    {
        let truck = game_logic.host_object_mut(truck_id).expect("truck mut");
        truck.set_carried_supply_boxes(4);
        truck.set_ai_state(
            AIState::ReturningResources,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let cash_before = game_logic.get_player(0).unwrap().resources.supplies;
    // The first update enters DockingCenter; even a zero authored delay
    // performs the action on the following update.
    game_logic.update_with_dt(1.0 / 30.0);
    game_logic.update_with_dt(1.0 / 30.0);
    let dropoffs = game_logic.take_supply_dropoff_events();
    assert_eq!(
        dropoffs.len(),
        1,
        "the truck must actually deliver its cargo"
    );
    assert_eq!(dropoffs[0].carrier_id, truck_id);
    assert_eq!(dropoffs[0].player_id, 0);
    assert_eq!(dropoffs[0].carried_amount, CARGO);
    assert_eq!(
        game_logic
            .host_object(truck_id)
            .unwrap()
            .stored_resources
            .supplies,
        0
    );
    assert_eq!(
        game_logic.get_player(0).unwrap().resources.supplies,
        cash_before + CARGO
    );
    assert_eq!(
        game_logic.supply_lines_bonus_cash_total(),
        0,
        "Supply Lines must not boost a non-Chinook collector"
    );
}

#[test]
fn loaded_combat_chinook_does_not_auto_gather() {
    use crate::game_logic::{DockKind, SupplyTruckMetadata, SupplyTruckState};

    let mut logic = GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 0;
    logic.add_player(player);
    ensure_test_infantry_template(&mut logic);

    let mut warehouse = ThingTemplate::new("FiniteWarehouse");
    warehouse
        .add_kind_of(KindOf::SupplySource)
        .set_health(100.0);
    warehouse.dock_kind = DockKind::SupplyWarehouse;
    warehouse.dock_starting_boxes = Some(10);
    logic.templates.insert(warehouse.name.clone(), warehouse);
    let source = logic
        .create_object("FiniteWarehouse", Team::Neutral, Vec3::new(2.0, 0.0, 0.0))
        .expect("warehouse");
    {
        let warehouse = logic.host_object_mut(source).expect("warehouse mut");
        warehouse.set_warehouse_boxes(10);
    }

    let chinook_id = create_test_combat_chinook(&mut logic, Vec3::ZERO);
    {
        let (chinook, attack_events) = logic
            .host_object_and_attack_events_mut(chinook_id)
            .expect("chinook mut");
        chinook.template_mut().supply_truck_metadata = Some(SupplyTruckMetadata {
            max_boxes: 8,
            warehouse_scan_distance: 700.0,
            warehouse_delay_frames: 0,
            center_delay_frames: 0,
            upgraded_supply_boost: 60,
        });
        chinook.set_target(
            Some(source),
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        chinook.set_ai_state(
            AIState::Gathering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        chinook.supply_truck_state = SupplyTruckState::DockingWarehouse;
        chinook.set_carried_supply_boxes(0);
    }
    let infantry = logic
        .create_object("TestInfantry", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .expect("infantry");
    {
        let chinook = logic.host_object_mut(chinook_id).expect("load");
        assert!(chinook.add_occupant(infantry), "load troop");
    }

    let _ = logic.update_support_states(&[chinook_id, source, infantry], 1.0 / 30.0);

    let cargo = logic
        .host_object(chinook_id)
        .expect("chinook after")
        .stored_resources
        .supplies;
    assert_eq!(cargo, 0, "loaded Combat Chinook must not gather");
    assert_eq!(
        logic.host_object(chinook_id).expect("state").ai_state(),
        AIState::Idle,
        "loaded Chinook must leave Gathering"
    );
    assert_eq!(
        logic
            .host_object(source)
            .expect("warehouse after")
            .warehouse_boxes(),
        10,
        "warehouse must stay full"
    );
}

#[test]
fn supply_truck_force_wanting_reenters_gathering() {
    use crate::game_logic::{DockKind, SupplyTruckMetadata, SupplyTruckState};

    let mut logic = GameLogic::new();
    let mut player = Player::new(0, Team::China, "China", true);
    player.resources.supplies = 0;
    logic.add_player(player);

    let mut truck = ThingTemplate::new("ChinaVehicleSupplyTruck");
    truck.add_kind_of(KindOf::Harvester).set_health(100.0);
    truck.sight_range = 200.0;
    truck.shroud_clearing_range = 200.0;
    truck.supply_truck_metadata = Some(SupplyTruckMetadata {
        max_boxes: 4,
        warehouse_scan_distance: 700.0,
        warehouse_delay_frames: 0,
        center_delay_frames: 0,
        upgraded_supply_boost: 0,
    });
    logic.templates.insert(truck.name.clone(), truck);

    let mut warehouse = ThingTemplate::new("FiniteWarehouse");
    warehouse
        .add_kind_of(KindOf::SupplySource)
        .set_health(100.0);
    warehouse.dock_kind = DockKind::SupplyWarehouse;
    warehouse.dock_starting_boxes = Some(10);
    logic.templates.insert(warehouse.name.clone(), warehouse);
    let source = logic
        .create_object("FiniteWarehouse", Team::Neutral, Vec3::new(20.0, 0.0, 0.0))
        .expect("warehouse");
    {
        let warehouse = logic.host_object_mut(source).expect("warehouse mut");
        warehouse.set_warehouse_boxes(10);
    }

    let collector_id = logic
        .create_object_for_player("ChinaVehicleSupplyTruck", 0, Vec3::ZERO)
        .expect("truck");
    {
        let collector = logic.host_object_mut(collector_id).expect("truck mut");
        collector.set_ai_state(
            AIState::Idle,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        collector.supply_truck_state = SupplyTruckState::Regrouping;
        collector.supply_truck_force_pending = true;
        collector.set_carried_supply_boxes(0);
        collector.stop_moving(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
    }

    // Admit this fixture's map before its first look, as load_map does.
    // Gathering samples this owner's visibility; no process-state cleanup.
    logic
        .world_services
        .shroud()
        .lock()
        .unwrap()
        .init_shroud_grid(512.0, 512.0);
    logic.update_main_crate_vision();
    let _ = logic.update_support_states(&[collector_id, source], 1.0 / 30.0);

    let after = logic.host_object(collector_id).expect("truck after");
    assert_eq!(
        after.ai_state(),
        AIState::Gathering,
        "force-wanting Idle must re-enter Wanting/Gathering"
    );
    assert_eq!(after.target, Some(source));
    assert!(
        !after.supply_truck_force_pending,
        "Wanting onEnter clears force"
    );
    assert_eq!(after.supply_truck_state, SupplyTruckState::Wanting);
}

#[test]
fn worker_gather_arms_mine_clearing_detail() {
    use crate::game_logic::{DockKind, SupplyTruckMetadata, SupplyTruckState};

    let mut logic = GameLogic::new();
    let mut player = Player::new(0, Team::GLA, "GLA", true);
    player.resources.supplies = 0;
    logic.add_player(player);

    let mut worker = ThingTemplate::new("GLAInfantryWorker");
    worker
        .add_kind_of(KindOf::Harvester)
        .add_kind_of(KindOf::Worker)
        .set_health(100.0);
    worker.supply_truck_metadata = Some(SupplyTruckMetadata {
        max_boxes: 1,
        warehouse_scan_distance: 700.0,
        warehouse_delay_frames: 0,
        center_delay_frames: 0,
        upgraded_supply_boost: 8,
    });
    logic.templates.insert(worker.name.clone(), worker);

    let mut warehouse = ThingTemplate::new("FiniteWarehouse");
    warehouse
        .add_kind_of(KindOf::SupplySource)
        .set_health(100.0);
    warehouse.dock_kind = DockKind::SupplyWarehouse;
    warehouse.dock_starting_boxes = Some(4);
    logic.templates.insert(warehouse.name.clone(), warehouse);
    let source = logic
        .create_object("FiniteWarehouse", Team::Neutral, Vec3::new(2.0, 0.0, 0.0))
        .expect("warehouse");

    let worker_id = logic
        .create_object_for_player("GLAInfantryWorker", 0, Vec3::ZERO)
        .expect("worker");
    {
        let (worker, attack_events) = logic
            .host_object_and_attack_events_mut(worker_id)
            .expect("worker mut");
        worker.set_target(
            Some(source),
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        worker.set_ai_state(
            AIState::Gathering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        worker.supply_truck_state = SupplyTruckState::DockingWarehouse;
        assert!(!worker.test_weapon_condition(8));
    }

    let _ = logic.update_support_states(&[worker_id, source], 1.0 / 30.0);

    let worker = logic.host_object(worker_id).expect("worker after");
    assert!(
        worker.test_weapon_condition(8),
        "gathering GLA worker must arm WEAPONSET_MINE_CLEARING_DETAIL"
    );
}

#[test]
fn garrison_enter_sets_garrisoned_state_and_capacity() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_garrison_template(&mut game_logic);

    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");
    let bunker_id = game_logic
        .create_object("TestBunker", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("bunker");

    let bunker = game_logic.host_object(bunker_id).expect("bunker");
    assert!(
        bunker.can_contain() && bunker.garrison_capacity() > 0,
        "TestBunker must be residual-garrisonable"
    );
    assert_eq!(bunker.garrison_count(), 0);
    let capacity = bunker.garrison_capacity();

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: bunker_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![infantry_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let infantry = game_logic.host_object(infantry_id).expect("infantry cmd");
    assert_eq!(
        infantry.ai_state(),
        AIState::Entering,
        "Enter command must start residual enter"
    );
    assert_eq!(infantry.target, Some(bunker_id));

    // Walk-into-range residual: close enough that Entering completes this frame.
    game_logic
        .update_ai(&[infantry_id, bunker_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");

    let bunker = game_logic.host_object(bunker_id).expect("bunker after");
    assert!(
        bunker.contained_units().contains(&infantry_id),
        "bunker must list garrisoned infantry"
    );
    assert_eq!(bunker.garrison_count(), 1);
    assert!(
        bunker.garrison_count() <= capacity,
        "must respect residual capacity"
    );

    let infantry = game_logic.host_object(infantry_id).expect("infantry after");
    assert_eq!(
        infantry.ai_state(),
        AIState::Garrisoned,
        "infantry must be Garrisoned after enter residual"
    );
    assert_eq!(infantry.contained_by, Some(bunker_id));
    assert!(!infantry.can_move(), "garrisoned units cannot move freely");
    assert_eq!(game_logic.garrison_enters(), 1);
}

#[test]
fn garrison_exit_frees_unit_and_capacity() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_garrison_template(&mut game_logic);

    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");
    let bunker_id = game_logic
        .create_object("TestBunker", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("bunker");

    // Force enter residual via Entering support-state.
    {
        let unit = game_logic
            .host_object_mut(infantry_id)
            .expect("infantry mut");
        unit.target = Some(bunker_id);
        unit.set_ai_state(
            AIState::Entering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    game_logic
        .update_ai(&[infantry_id, bunker_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert_eq!(
        game_logic.host_object(infantry_id).unwrap().ai_state(),
        AIState::Garrisoned
    );
    assert_eq!(game_logic.garrison_enters(), 1);

    // Evacuate from selected bunker (structure inventory residual).
    game_logic.queue_command(GameCommand {
        command_type: CommandType::Evacuate,
        player_id: 0,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![bunker_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    // Evacuate enters AI_EXIT; capacity is released by the following update.
    assert_eq!(game_logic.host_object(infantry_id).unwrap().ai_state(), AIState::Exiting);
    game_logic.update_ai(&[infantry_id], 1.0 / 30.0).unwrap();

    let bunker = game_logic
        .host_object(bunker_id)
        .expect("bunker after exit");
    assert!(
        !bunker.contained_units().contains(&infantry_id),
        "evacuate must free garrison capacity"
    );
    assert_eq!(bunker.garrison_count(), 0);

    let infantry = game_logic.host_object(infantry_id).expect("infantry free");
    // C++ GarrisonContain::exitObjectViaDoor walks the occupant out
    // (burst/left/right); the unit is free but still completing its walk.
    assert_eq!(infantry.ai_state(), AIState::Moving);
    assert!(infantry.contained_by.is_none());
    assert!(infantry.target.is_none());
    assert!(infantry.can_move(), "exited unit must be free to move");
    assert_eq!(game_logic.garrison_exits(), 1);
}

#[test]
fn garrison_capacity_full_rejects_enter() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_garrison_template(&mut game_logic);

    let bunker_id = game_logic
        .create_object("TestBunker", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("bunker");

    // Shrink residual capacity to 1 for a fast full test.
    {
        let bunker = game_logic.host_object_mut(bunker_id).expect("bunker mut");
        if let Some(data) = bunker.building_data.as_mut() {
            data.max_garrison = 1;
        }
    }

    let first_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .expect("first");
    {
        let unit = game_logic.host_object_mut(first_id).unwrap();
        unit.target = Some(bunker_id);
        unit.set_ai_state(
            AIState::Entering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    game_logic
        .update_ai(&[first_id, bunker_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert!(
        game_logic
            .host_object(bunker_id)
            .unwrap()
            .contained_units()
            .contains(&first_id)
    );

    let second_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(3.0, 0.0, 0.0))
        .expect("second");

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: bunker_id,
        },
        player_id: 0,
        command_id: 3,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![second_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let second = game_logic.host_object(second_id).expect("second after");
    assert_ne!(
        second.ai_state(),
        AIState::Entering,
        "full garrison must reject Enter"
    );
    assert_ne!(second.target, Some(bunker_id));
    assert_eq!(
        game_logic.host_object(bunker_id).unwrap().garrison_count(),
        1,
        "capacity stays full at residual max"
    );
}

#[test]
fn garrison_rejects_vehicle_enter_structure() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    ensure_test_garrison_template(&mut game_logic);

    let tank_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("tank");
    let bunker_id = game_logic
        .create_object("TestBunker", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("bunker");

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: bunker_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![tank_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let tank = game_logic.host_object(tank_id).expect("tank");
    assert_ne!(tank.ai_state(), AIState::Entering);
    assert_ne!(tank.target, Some(bunker_id));
}

#[test]
fn garrison_really_damaged_rejects_enter() {
    use crate::command_system::{CommandType, GameCommand};
    use generals_sim::object::BodyDamageType;

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_garrison_template(&mut game_logic);

    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");
    let bunker_id = game_logic
        .create_object("TestBunker", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("bunker");

    {
        let bunker = game_logic.host_object_mut(bunker_id).expect("bunker mut");
        bunker.internal_change_health(200.0 - bunker.health.current);
        assert_eq!(bunker.body_damage_state, BodyDamageType::ReallyDamaged);
    }

    assert!(
        !game_logic.can_unit_enter_normal_target(infantry_id, bunker_id),
        "ReallyDamaged garrison must reject new occupants"
    );

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: bunker_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![infantry_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let infantry = game_logic.host_object(infantry_id).expect("infantry");
    assert_ne!(
        infantry.ai_state(),
        AIState::Entering,
        "Enter command must not start against a ReallyDamaged wreck"
    );
    assert_ne!(infantry.target, Some(bunker_id));
}

#[test]
fn garrison_really_damaged_edge_ejects_occupants() {
    use generals_sim::object::BodyDamageType;

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_garrison_template(&mut game_logic);

    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");
    let bunker_id = game_logic
        .create_object("TestBunker", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("bunker");

    {
        let unit = game_logic
            .host_object_mut(infantry_id)
            .expect("infantry mut");
        unit.target = Some(bunker_id);
        unit.set_ai_state(
            AIState::Entering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    game_logic
        .update_ai(&[infantry_id, bunker_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert_eq!(
        game_logic.host_object(infantry_id).unwrap().ai_state(),
        AIState::Garrisoned
    );
    assert!(
        game_logic
            .host_object(bunker_id)
            .unwrap()
            .contained_units()
            .contains(&infantry_id)
    );

    let (destroyed, _) = game_logic.apply_host_damage(bunker_id, 800.0).unwrap();
    assert!(!destroyed, "bunker must survive as a ReallyDamaged wreck");
    assert_eq!(
        game_logic.host_object(bunker_id).unwrap().body_damage_state,
        BodyDamageType::ReallyDamaged
    );
    // GarrisonContain.cpp:1724-1732 orders every passenger out on the edge
    // (orderAllPassengersToExit(CMD_FROM_AI, FALSE)). That command enters
    // AI_EXIT; it does not unlink the occupant inside the damage callback.
    let _ = game_logic.flush_pending_garrison_really_damaged_ejects();

    let infantry = game_logic.host_object(infantry_id).expect("infantry ordered");
    assert_eq!(infantry.contained_by, Some(bunker_id));
    assert_eq!(infantry.ai_state(), AIState::Exiting);
    assert!(
        game_logic
            .host_object(bunker_id)
            .unwrap()
            .contained_units()
            .contains(&infantry_id)
    );

    game_logic
        .update_ai(&[infantry_id, bunker_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    let bunker = game_logic.host_object(bunker_id).expect("bunker after");
    assert!(
        !bunker.contained_units().contains(&infantry_id),
        "the AI_EXIT update must eject once garrison door checks pass"
    );
    assert_eq!(bunker.garrison_count(), 0);

    let infantry = game_logic.host_object(infantry_id).expect("infantry after");
    assert!(
        infantry.contained_by.is_none(),
        "ejected occupant must leave the container"
    );
    assert_ne!(
        infantry.ai_state(),
        AIState::Garrisoned,
        "ejected occupant must not stay Garrisoned"
    );
}

#[test]
fn garrison_side_evacuation_consumes_the_driving_world_random_stream() {
    use game_engine::common::random_value::with_session_random;

    fn world(disposition: u8, seed: u32) -> (GameLogic, ObjectId, ObjectId) {
        let mut world = GameLogic::new();
        ensure_test_infantry_template(&mut world);
        ensure_test_garrison_template(&mut world);
        let unit = world
            .create_object("TestInfantry", Team::USA, Vec3::new(2.0, 0.0, 0.0))
            .unwrap();
        let bunker = world.create_object("TestBunker", Team::USA, Vec3::ZERO).unwrap();
        let infantry = world.host_object_mut(unit).unwrap();
        infantry.target = Some(bunker);
        infantry.set_ai_state(
            AIState::Entering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        world.update_ai(&[unit, bunker], 1.0 / 30.0).unwrap();
        assert_eq!(world.host_object(unit).unwrap().contained_by, Some(bunker));
        world.host_object_mut(bunker).unwrap().set_garrison_evac_disposition(disposition);
        world.set_logic_random_seed(seed);
        (world, unit, bunker)
    }

    fn check_exit(
        world: &mut GameLogic,
        unit: ObjectId,
        bunker: ObjectId,
        ambient: &GameLogic,
        side: Option<f32>,
    ) {
        let mut rng = world.logic_random.snapshot();
        let ambient_seed = ambient.logic_random.seed_words();
        let expected = side.map(|sign| {
            let geometry = world.host_object(bunker).unwrap().geometry_info();
            let length = if geometry.authored { geometry.major_radius } else { 20.0 };
            let width = if geometry.authored { geometry.minor_radius } else { 10.0 };
            // GarrisonContain.cpp:1521-1527 draws door X/Y before walk X.
            let door = Vec3::new(
                rng.next_real(-length / 4.0, length / 4.0),
                0.0,
                rng.next_real(width / 2.0, 2.0 * width) * sign,
            );
            let walk = Vec3::new(rng.next_real(-length, length), 0.0, width * 10.0 * sign);
            (door, walk)
        });
        with_session_random(&ambient.logic_random, || {
            world.walk_unit_via_open_contain_exit(unit, bunker);
        });
        assert_eq!(world.logic_random.seed_words(), rng.seed_words(), "driving RNG");
        assert_eq!(ambient.logic_random.seed_words(), ambient_seed, "enclosing RNG");
        let occupant = world.host_object(unit).unwrap();
        assert_eq!(occupant.contained_by, None);
        if let Some((door, walk)) = expected {
            assert_eq!(occupant.get_position(), door);
            assert_eq!(occupant.movement.target_position, Some(walk));
        }
    }

    let (mut left, unit, bunker) = world(1, 17);
    let (mut right, right_unit, right_bunker) = world(2, 93);
    assert_eq!((unit, bunker), (right_unit, right_bunker));
    check_exit(&mut left, unit, bunker, &right, Some(1.0));
    check_exit(&mut right, unit, bunker, &left, Some(-1.0));

    let (mut center, unit, bunker) = world(3, 41);
    check_exit(&mut center, unit, bunker, &left, None);
}

#[test]
fn garrisonable_until_destroyed_still_allows_occupy_when_really_damaged() {
    use generals_sim::object::BodyDamageType;

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_garrison_template(&mut game_logic);

    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");
    let bunker_id = game_logic
        .create_object("TestBunker", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("bunker");

    {
        let bunker = game_logic.host_object_mut(bunker_id).expect("bunker mut");
        bunker
            .template_mut()
            .add_kind_of(KindOf::GarrisonableUntilDestroyed);
        bunker.internal_change_health(200.0 - bunker.health.current);
        assert_eq!(bunker.body_damage_state, BodyDamageType::ReallyDamaged);
    }

    assert!(
        game_logic.can_unit_enter_normal_target(infantry_id, bunker_id),
        "GARRISONABLE_UNTIL_DESTROYED must still accept occupants when ReallyDamaged"
    );

    {
        let unit = game_logic
            .host_object_mut(infantry_id)
            .expect("infantry mut");
        unit.target = Some(bunker_id);
        unit.set_ai_state(
            AIState::Entering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    game_logic
        .update_ai(&[infantry_id, bunker_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert_eq!(
        game_logic.host_object(infantry_id).unwrap().ai_state(),
        AIState::Garrisoned,
        "Firebase-style bunker must still complete occupy"
    );
    assert!(
        game_logic
            .host_object(bunker_id)
            .unwrap()
            .contained_units()
            .contains(&infantry_id)
    );

    let (destroyed, _) = game_logic.apply_host_damage(bunker_id, 50.0).unwrap();
    assert!(!destroyed);
    assert_eq!(
        game_logic.host_object(bunker_id).unwrap().body_damage_state,
        BodyDamageType::ReallyDamaged
    );
    assert!(
        game_logic
            .host_object(bunker_id)
            .unwrap()
            .contained_units()
            .contains(&infantry_id),
        "GARRISONABLE_UNTIL_DESTROYED must not eject on ReallyDamaged"
    );
}

#[test]
fn garrison_fire_from_garrison_damages_nearby_enemy() {
    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    ensure_test_tank_template(&mut game_logic);
    ensure_test_garrison_template(&mut game_logic);

    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .expect("infantry");
    let bunker_id = game_logic
        .create_object("TestBunker", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("bunker");
    let enemy_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(30.0, 0.0, 0.0))
        .expect("enemy");

    // Equip residual weapon + force garrisoned state.
    {
        let (unit, fixture_partition_unit) = game_logic
            .host_object_and_partition_mut(infantry_id)
            .unwrap();
        crate::fixture_content::arm_with_stats(
            unit,
            // Instant-hit (WeaponSpeed 999999): a finite WeaponSpeed is C++
            // Weapon::fireWeaponTemplate delayed damage (distance / speed
            // frames), which one update_combat would not deliver.  A fresh
            // authored weapon is READY_TO_FIRE on the frame clock
            // (next_fire_frame 0), so no float last-fire leftover is needed.
            crate::game_logic::Weapon {
                damage: 40.0,
                range: 100.0,
                reload_time: 0.1,
                projectile_speed: 0.0,
                ..Default::default()
            },
        );
        unit.target = Some(bunker_id);
        unit.set_contained_by_with_partition_owner(Some(bunker_id), true, fixture_partition_unit);
        unit.set_ai_state(
            AIState::Garrisoned,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        unit.set_position_with_partition_owner(
            Vec3::new(0.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_unit,
        );
    }
    {
        let bunker = game_logic.host_object_mut(bunker_id).unwrap();
        assert!(bunker.add_occupant(infantry_id));
    }

    let enemy_hp_before = game_logic
        .host_object(enemy_id)
        .map(|e| e.health.current)
        .unwrap_or(0.0);

    let _ = game_logic.update_combat(&[infantry_id, bunker_id, enemy_id], 1.0 / 30.0);

    let enemy_hp_after = game_logic
        .host_object(enemy_id)
        .map(|e| e.health.current)
        .unwrap_or(0.0);
    assert!(
        enemy_hp_after < enemy_hp_before,
        "garrison residual fire must damage nearby enemy (before={enemy_hp_before}, after={enemy_hp_after})"
    );
    assert!(
        game_logic.garrison_fires() > 0,
        "fire-from-garrison residual counter must advance"
    );
    assert_eq!(
        game_logic.host_object(infantry_id).unwrap().ai_state(),
        AIState::Garrisoned,
        "firing must not eject garrisoned unit"
    );
    assert_eq!(
        game_logic.host_object(infantry_id).unwrap().contained_by,
        Some(bunker_id)
    );
}

#[test]
fn garrison_barracks_not_garrisonable() {
    let mut game_logic = GameLogic::new();
    ensure_test_barracks_template(&mut game_logic);
    let barracks_id = game_logic
        .create_object("TestBarracks", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("barracks");
    let barracks = game_logic.host_object(barracks_id).unwrap();
    assert!(
        !barracks.can_contain(),
        "faction barracks must not accept residual garrison"
    );
    assert_eq!(barracks.garrison_capacity(), 0);
}

#[test]
fn transport_enter_sets_docked_state_and_capacity() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_infantry_template(&mut game_logic);
    let transport_id = create_test_transport(&mut game_logic, Vec3::new(0.0, 0.0, 0.0), 5);
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");

    // The shroud manager is a process-global singleton while ObjectIds are
    // reused per GameLogic instance, so earlier tests in this binary leave
    // (player, ObjectId) rows behind. A C++ match rebuilds shroud state
    // (ShroudManager::clear_all "multiplayer match initialization"), so this
    // fixture resets it to the fresh-process state before gating paths run.
    game_logic
        .world_services
        .shroud()
        .lock()
        .expect("shroud")
        .clear_all();
    let transport = game_logic.host_object(transport_id).expect("transport");
    assert!(
        transport.can_contain() && transport.transport_capacity() == 5,
        "TestTransport must expose residual capacity"
    );
    assert_eq!(transport.transport_count(), 0);

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: transport_id,
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![infantry_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let infantry = game_logic.host_object(infantry_id).expect("infantry cmd");
    assert_eq!(
        infantry.ai_state(),
        AIState::Entering,
        "Enter command must start residual transport enter"
    );
    assert_eq!(infantry.target, Some(transport_id));

    game_logic
        .update_ai(&[infantry_id, transport_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");

    let transport = game_logic
        .host_object(transport_id)
        .expect("transport after");
    assert!(
        transport.contained_units().contains(&infantry_id),
        "transport must list loaded infantry"
    );
    assert_eq!(transport.transport_count(), 1);
    assert!(transport.transport_count() <= transport.transport_capacity());

    let infantry = game_logic.host_object(infantry_id).expect("infantry after");
    assert_eq!(
        infantry.ai_state(),
        AIState::Docked,
        "infantry must be Docked after transport residual load"
    );
    assert_eq!(infantry.contained_by, Some(transport_id));
    assert!(!infantry.can_move(), "loaded units cannot move freely");
    assert_eq!(game_logic.transport_loads(), 1);
    assert_eq!(
        game_logic.garrison_enters(),
        0,
        "vehicle load must not count as structure garrison"
    );
}

#[test]
fn transport_load_two_unload_both_free() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_infantry_template(&mut game_logic);
    let transport_id = create_test_transport(&mut game_logic, Vec3::new(0.0, 0.0, 0.0), 5);

    let unit_a = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .expect("unit a");
    let unit_b = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("unit b");

    // The shroud manager is a process-global singleton while ObjectIds are
    // reused per GameLogic instance, so earlier tests in this binary leave
    // (player, ObjectId) rows behind. A C++ match rebuilds shroud state
    // (ShroudManager::clear_all "multiplayer match initialization"), so this
    // fixture resets it to the fresh-process state before gating paths run.
    game_logic
        .world_services
        .shroud()
        .lock()
        .expect("shroud")
        .clear_all();
    // Load both via Enter (walk-into-range completes same frame).
    for unit_id in [unit_a, unit_b] {
        {
            let unit = game_logic.host_object_mut(unit_id).expect("unit mut");
            unit.target = Some(transport_id);
            unit.set_ai_state(
                AIState::Entering,
                0,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
        }
        game_logic
            .update_ai(&[unit_id, transport_id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
    }

    let transport = game_logic
        .host_object(transport_id)
        .expect("transport loaded");
    assert!(
        transport.contained_units().contains(&unit_a)
            && transport.contained_units().contains(&unit_b),
        "both infantry must be loaded"
    );
    assert_eq!(transport.transport_count(), 2);
    assert_eq!(game_logic.transport_loads(), 2);

    for unit_id in [unit_a, unit_b] {
        let unit = game_logic.host_object(unit_id).expect("loaded unit");
        assert_eq!(unit.ai_state(), AIState::Docked);
        assert_eq!(unit.contained_by, Some(transport_id));
        assert!(!unit.can_move());
    }

    // Unload all (selected transport Evacuate / Exit residual).
    game_logic.queue_command(GameCommand {
        command_type: CommandType::Evacuate,
        player_id: 0,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![transport_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    for unit_id in [unit_a, unit_b] {
        assert_eq!(game_logic.host_object(unit_id).unwrap().ai_state(), AIState::Exiting);
        assert_eq!(game_logic.host_object(unit_id).unwrap().contained_by, Some(transport_id));
    }
    game_logic.update_ai(&[unit_a, unit_b], 1.0 / 30.0).unwrap();

    let transport = game_logic
        .host_object(transport_id)
        .expect("transport empty");
    assert!(
        transport.contained_units().is_empty(),
        "evacuate must clear all transport occupants"
    );
    assert_eq!(transport.transport_count(), 0);

    for unit_id in [unit_a, unit_b] {
        let unit = game_logic.host_object(unit_id).expect("freed unit");
        // C++ OpenContain::exitObjectViaDoor places the rider at ExitStart
        // and issues aiFollowPath to ExitEnd (OpenContain.cpp:915-1020);
        // the freed rider walks out instead of Idling in place.
        assert_eq!(
            unit.ai_state(),
            AIState::Moving,
            "unloaded unit must walk its exit path (C++ aiFollowPath)"
        );
        assert!(unit.contained_by.is_none(), "contained_by must clear");
        assert!(unit.target.is_none());
        assert!(unit.can_move(), "unloaded unit must be free to move");
    }

    assert_eq!(game_logic.transport_unloads(), 2);
    assert_eq!(
        game_logic.garrison_exits(),
        0,
        "transport unload must not count as garrison exit"
    );
}

#[test]
fn transport_exit_command_unloads_all() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_infantry_template(&mut game_logic);
    let transport_id = create_test_transport(&mut game_logic, Vec3::new(0.0, 0.0, 0.0), 4);
    let unit_a = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .expect("a");
    let unit_b = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("b");

    // The shroud manager is a process-global singleton while ObjectIds are
    // reused per GameLogic instance, so earlier tests in this binary leave
    // (player, ObjectId) rows behind. A C++ match rebuilds shroud state
    // (ShroudManager::clear_all "multiplayer match initialization"), so this
    // fixture resets it to the fresh-process state before gating paths run.
    game_logic
        .world_services
        .shroud()
        .lock()
        .expect("shroud")
        .clear_all();
    for unit_id in [unit_a, unit_b] {
        {
            let unit = game_logic.host_object_mut(unit_id).unwrap();
            unit.target = Some(transport_id);
            unit.set_ai_state(
                AIState::Entering,
                0,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
        }
        game_logic
            .update_ai(&[unit_id, transport_id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
    }
    assert_eq!(
        game_logic
            .host_object(transport_id)
            .unwrap()
            .transport_count(),
        2
    );

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Exit,
        player_id: 0,
        command_id: 3,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![transport_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    for unit_id in [unit_a, unit_b] {
        assert_eq!(game_logic.host_object(unit_id).unwrap().ai_state(), AIState::Exiting);
        assert_eq!(game_logic.host_object(unit_id).unwrap().contained_by, Some(transport_id));
    }
    game_logic.update_ai(&[unit_a, unit_b], 1.0 / 30.0).unwrap();

    assert!(
        game_logic
            .host_object(transport_id)
            .unwrap()
            .contained_units()
            .is_empty()
    );
    assert!(game_logic.host_object(unit_a).unwrap().can_move());
    assert!(game_logic.host_object(unit_b).unwrap().can_move());
    assert_eq!(game_logic.transport_unloads(), 2);
}

#[test]
fn transport_capacity_full_rejects_enter() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_infantry_template(&mut game_logic);
    let transport_id = create_test_transport(&mut game_logic, Vec3::new(0.0, 0.0, 0.0), 1);
    // The shroud manager is a process-global singleton while ObjectIds are
    // reused per GameLogic instance, so earlier tests in this binary leave
    // (player, ObjectId) rows behind. A C++ match rebuilds shroud state
    // (ShroudManager::clear_all "multiplayer match initialization"), so this
    // fixture resets it to the fresh-process state before gating paths run.
    game_logic
        .world_services
        .shroud()
        .lock()
        .expect("shroud")
        .clear_all();

    let first_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .expect("first");
    {
        let unit = game_logic.host_object_mut(first_id).unwrap();
        unit.target = Some(transport_id);
        unit.set_ai_state(
            AIState::Entering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    game_logic
        .update_ai(&[first_id, transport_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert!(
        game_logic
            .host_object(transport_id)
            .unwrap()
            .contained_units()
            .contains(&first_id)
    );

    let second_id = game_logic
        .create_object("TestInfantry", Team::USA, Vec3::new(3.0, 0.0, 0.0))
        .expect("second");

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: transport_id,
        },
        player_id: 0,
        command_id: 4,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![second_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let second = game_logic.host_object(second_id).expect("second after");
    assert_ne!(
        second.ai_state(),
        AIState::Entering,
        "full transport must reject Enter"
    );
    assert_ne!(second.target, Some(transport_id));
    assert_eq!(
        game_logic
            .host_object(transport_id)
            .unwrap()
            .transport_count(),
        1
    );
}

#[test]
fn overlord_bunker_without_bunker_rejects_enter() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_infantry_template(&mut game_logic);
    // No portable rider means no redirected infantry container.
    let overlord_id = create_test_overlord(&mut game_logic, Vec3::new(0.0, 0.0, 0.0), None);
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");

    let overlord = game_logic.host_object(overlord_id).expect("overlord");
    assert!(
        overlord.is_overlord_style_container(),
        "TestOverlord must mark overlord-style residual"
    );
    assert!(overlord.overlord_portable_occupant.is_none());
    assert!(
        overlord.can_contain(),
        "unupgraded Overlord retains its literal portable payload interface"
    );
    assert_eq!(overlord.transport_capacity(), 1);
    assert!(!game_logic.can_unit_enter_normal_target(infantry_id, overlord_id));

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: overlord_id,
        },
        player_id: 1,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![infantry_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let infantry = game_logic.host_object(infantry_id).expect("infantry");
    assert_ne!(
        infantry.ai_state(),
        AIState::Entering,
        "enter must be rejected without bunker residual"
    );
    assert_ne!(infantry.target, Some(overlord_id));
    assert_eq!(game_logic.overlord_bunker_enters(), 0);
}

#[test]
fn overlord_bunker_enter_sets_docked_state_and_capacity() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    // C++ TransportContain requires the rider's controlling player to equal
    // the transport's; fixtures model that with a live China player.
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_infantry_template(&mut game_logic);
    // C++ ChinaTankOverlordBattleBunker TransportContain Slots = 5.
    let overlord_id = create_test_overlord(&mut game_logic, Vec3::new(0.0, 0.0, 0.0), Some(5));
    let payload_id = game_logic
        .host_object(overlord_id)
        .unwrap()
        .overlord_portable_occupant
        .unwrap();
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");

    let overlord = game_logic.host_object(overlord_id).expect("overlord");
    assert!(overlord.can_contain());
    assert_eq!(overlord.transport_capacity(), 1);
    assert_eq!(
        game_logic
            .host_object(payload_id)
            .unwrap()
            .transport_capacity(),
        5
    );
    assert_eq!(overlord.transport_count(), 1);

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: overlord_id,
        },
        player_id: 1,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![infantry_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let infantry = game_logic.host_object(infantry_id).expect("infantry cmd");
    assert_eq!(
        infantry.ai_state(),
        AIState::Entering,
        "Enter command must start residual Overlord bunker enter"
    );
    assert_eq!(infantry.target, Some(overlord_id));

    game_logic
        .update_ai(&[infantry_id, overlord_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");

    let overlord = game_logic.host_object(overlord_id).expect("overlord after");
    assert!(
        game_logic
            .host_object(payload_id)
            .unwrap()
            .contained_units()
            .contains(&infantry_id),
        "Overlord bunker residual must list loaded infantry"
    );
    assert_eq!(overlord.transport_count(), 1);
    assert!(overlord.transport_count() <= overlord.transport_capacity());

    let infantry = game_logic.host_object(infantry_id).expect("infantry after");
    assert_eq!(
        infantry.ai_state(),
        AIState::Docked,
        "infantry must be Docked after Overlord bunker residual load"
    );
    assert_eq!(infantry.contained_by, Some(payload_id));
    assert!(!infantry.can_move(), "loaded units cannot move freely");
    assert_eq!(game_logic.overlord_bunker_enters(), 1);
    assert_eq!(
        game_logic.transport_loads(),
        0,
        "Overlord bunker enter must not count as generic transport load"
    );
    assert_eq!(
        game_logic.garrison_enters(),
        0,
        "Overlord bunker enter must not count as structure garrison"
    );
}

#[test]
fn overlord_bunker_payload_sink_does_not_transfer_ordinary_infantry_experience() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_infantry_template(&mut game_logic);
    let overlord_id = create_test_overlord(&mut game_logic, Vec3::new(0.0, 0.0, 0.0), Some(5));
    let payload_id = game_logic
        .host_object(overlord_id)
        .unwrap()
        .overlord_portable_occupant
        .unwrap();
    let infantry_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(2.0, 0.0, 0.0))
        .expect("infantry");
    {
        let overlord = game_logic.host_object_mut(overlord_id).expect("overlord");
        overlord.template_mut().is_trainable = true;
    }

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: overlord_id,
        },
        player_id: 1,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![infantry_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    game_logic
        .update_ai(&[infantry_id, overlord_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");

    let infantry = game_logic.host_object(infantry_id).expect("rider");
    assert_eq!(
        infantry.experience_sink, None,
        "TransportContain infantry do not inherit the outer payload experience sink"
    );

    game_logic
        .host_object_mut(infantry_id)
        .unwrap()
        .template_mut()
        .is_trainable = true;
    game_logic.award_experience(infantry_id, 40.0);
    let infantry = game_logic.host_object(infantry_id).expect("rider after xp");
    let overlord = game_logic.host_object(overlord_id).expect("tank after xp");
    assert_eq!(
        infantry.experience.current, 40.0,
        "ordinary bunker infantry retain their kill XP"
    );
    assert_eq!(
        overlord.experience.current, 0.0,
        "tank receives payload XP, not ordinary infantry XP"
    );
    assert_eq!(
        game_logic.host_object(payload_id).unwrap().experience_sink,
        Some(overlord_id)
    );
    game_logic
        .host_object_mut(payload_id)
        .unwrap()
        .template_mut()
        .is_trainable = true;
    game_logic.award_experience(payload_id, 20.0);
    assert_eq!(
        game_logic
            .host_object(overlord_id)
            .unwrap()
            .experience
            .current,
        20.0
    );
}

#[test]
fn overlord_bunker_load_two_unload_both_free() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_infantry_template(&mut game_logic);
    let overlord_id = create_test_overlord(&mut game_logic, Vec3::new(0.0, 0.0, 0.0), Some(5));
    let payload_id = game_logic
        .host_object(overlord_id)
        .unwrap()
        .overlord_portable_occupant
        .unwrap();

    let unit_a = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(1.0, 0.0, 0.0))
        .expect("unit a");
    let unit_b = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(2.0, 0.0, 0.0))
        .expect("unit b");

    // The shroud manager is a process-global singleton while ObjectIds are
    // reused per GameLogic instance, so earlier tests in this binary leave
    // (player, ObjectId) rows behind. A C++ match rebuilds shroud state
    // (ShroudManager::clear_all "multiplayer match initialization"), so this
    // fixture resets it to the fresh-process state before gating paths run.
    game_logic
        .world_services
        .shroud()
        .lock()
        .expect("shroud")
        .clear_all();
    for unit_id in [unit_a, unit_b] {
        {
            let unit = game_logic.host_object_mut(unit_id).expect("unit mut");
            unit.target = Some(overlord_id);
            unit.set_ai_state(
                AIState::Entering,
                0,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
        }
        game_logic
            .update_ai(&[unit_id, overlord_id], 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
    }

    let overlord = game_logic
        .host_object(overlord_id)
        .expect("overlord loaded");
    assert!(
        game_logic
            .host_object(payload_id)
            .unwrap()
            .contained_units()
            .contains(&unit_a)
            && game_logic
                .host_object(payload_id)
                .unwrap()
                .contained_units()
                .contains(&unit_b),
        "both infantry must be loaded into Overlord bunker residual"
    );
    assert_eq!(overlord.transport_count(), 1);
    assert_eq!(
        game_logic
            .host_object(payload_id)
            .unwrap()
            .transport_count(),
        2
    );
    assert_eq!(game_logic.overlord_bunker_enters(), 2);

    for unit_id in [unit_a, unit_b] {
        let unit = game_logic.host_object(unit_id).expect("loaded unit");
        assert_eq!(unit.ai_state(), AIState::Docked);
        assert_eq!(unit.contained_by, Some(payload_id));
        assert!(!unit.can_move());
    }

    // Unload all (selected Overlord Evacuate residual).
    game_logic.queue_command(GameCommand {
        command_type: CommandType::Evacuate,
        player_id: 1,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![overlord_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    for unit_id in [unit_a, unit_b] {
        assert_eq!(game_logic.host_object(unit_id).unwrap().ai_state(), AIState::Exiting);
        assert_eq!(game_logic.host_object(unit_id).unwrap().contained_by, Some(payload_id));
    }
    game_logic.update_ai(&[unit_a, unit_b], 1.0 / 30.0).unwrap();

    let overlord = game_logic.host_object(overlord_id).expect("overlord empty");
    assert!(
        game_logic
            .host_object(payload_id)
            .unwrap()
            .contained_units()
            .is_empty(),
        "evacuate must clear all Overlord bunker residual occupants"
    );
    assert_eq!(overlord.transport_count(), 1);

    for unit_id in [unit_a, unit_b] {
        let unit = game_logic.host_object(unit_id).expect("freed unit");
        // C++ OpenContain::exitObjectViaDoor places the rider at ExitStart
        // and issues aiFollowPath to ExitEnd (OpenContain.cpp:915-1020);
        // the freed rider walks out instead of Idling in place.
        assert_eq!(
            unit.ai_state(),
            AIState::Moving,
            "unloaded unit must walk its exit path (C++ aiFollowPath)"
        );
        assert!(unit.contained_by.is_none(), "contained_by must clear");
        assert!(unit.target.is_none());
        assert!(unit.can_move(), "unloaded unit must be free to move");
    }

    assert_eq!(game_logic.overlord_bunker_exits(), 2);
    assert_eq!(
        game_logic.transport_unloads(),
        0,
        "Overlord bunker unload must not count as generic transport unload"
    );
    assert_eq!(
        game_logic.garrison_exits(),
        0,
        "Overlord bunker unload must not count as garrison exit"
    );
}

#[test]
fn overlord_bunker_capacity_full_rejects_enter() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::China);
    ensure_test_infantry_template(&mut game_logic);
    let overlord_id = create_test_overlord(&mut game_logic, Vec3::new(0.0, 0.0, 0.0), Some(1));
    let payload_id = game_logic
        .host_object(overlord_id)
        .unwrap()
        .overlord_portable_occupant
        .unwrap();

    let first_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(1.0, 0.0, 0.0))
        .expect("first");
    {
        let unit = game_logic.host_object_mut(first_id).unwrap();
        unit.target = Some(overlord_id);
        unit.set_ai_state(
            AIState::Entering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    game_logic
        .update_ai(&[first_id, overlord_id], 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
    assert!(
        game_logic
            .host_object(payload_id)
            .unwrap()
            .contained_units()
            .contains(&first_id)
    );

    let second_id = game_logic
        .create_object("TestInfantry", Team::China, Vec3::new(3.0, 0.0, 0.0))
        .expect("second");

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: overlord_id,
        },
        player_id: 1,
        command_id: 4,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![second_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let second = game_logic.host_object(second_id).expect("second after");
    assert_ne!(
        second.ai_state(),
        AIState::Entering,
        "full Overlord bunker residual must reject Enter"
    );
    assert_ne!(second.target, Some(overlord_id));
    assert_eq!(
        game_logic
            .host_object(payload_id)
            .unwrap()
            .transport_count(),
        1
    );
}

#[test]
fn overlord_bunker_rejects_vehicle_enter() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    let overlord_id = create_test_overlord(&mut game_logic, Vec3::new(0.0, 0.0, 0.0), Some(5));
    let payload_id = game_logic
        .host_object(overlord_id)
        .unwrap()
        .overlord_portable_occupant
        .unwrap();
    let tank_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(2.0, 0.0, 0.0))
        .expect("tank");

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter {
            target_id: overlord_id,
        },
        player_id: 1,
        command_id: 5,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![tank_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    let tank = game_logic.host_object(tank_id).expect("tank");
    assert_ne!(
        tank.ai_state(),
        AIState::Entering,
        "vehicles must not enter Overlord BattleBunker residual"
    );
    assert_eq!(game_logic.overlord_bunker_enters(), 0);
    assert!(
        game_logic
            .host_object(payload_id)
            .unwrap()
            .contained_units()
            .is_empty()
    );
}
