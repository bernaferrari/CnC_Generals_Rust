use super::*;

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
        .definitions.templates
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
                .definitions.templates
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
        .definitions.templates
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

    // Missing the first payment while incomplete does not restart the
    // interval on completion. The second deadline is still frame 120.
    let due = BLACK_MARKET_DEPOSIT_INTERVAL_FRAMES * 2;
    assert_eq!(
        game_logic.black_markets().peek_next_deposit(market_id),
        Some(due)
    );
    let obj = game_logic.host_object_mut(market_id).unwrap();
    obj.work.construction.percent = 1.0;
    obj.set_status_under_construction(false);
    game_logic.set_current_frame((due - 1).into());
    game_logic.update_black_market_deposits();
    assert_eq!(game_logic.black_market_deposits(), 0);
    game_logic.set_current_frame(due.into());
    game_logic.update_black_market_deposits();
    assert_eq!(game_logic.black_market_deposits(), 1);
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
        .definitions.templates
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

fn market_world(capture_bonus: u32) -> GameLogic {
    let mut world = GameLogic::with_motion_rules(generals_sim::world_rules::MotionRules::Classic);
    let ini = format!(
        "Object GLABlackMarket
          KindOf = STRUCTURE FS_BLACK_MARKET
          Body = ActiveBody BodyTag
            MaxHealth = 100
            InitialHealth = 100
          End
          Behavior = AutoDepositUpdate Income
            DepositTiming = 1000
            DepositAmount = 30
            InitialCaptureBonus = {capture_bonus}
            ActualMoney = Yes
          End
        End"
    );
    world
        .admit_object_ini_sources([("market.ini".into(), ini)])
        .unwrap();
    for (id, team, name) in [(0, Team::GLA, "GLA"), (1, Team::USA, "USA")] {
        let mut player = Player::new(id, team, name, true);
        player.resources.supplies = 0;
        world.add_player(player);
    }
    world
}

#[test]
fn black_market_capture_restarts_clock_even_without_a_bonus() {
    let mut world = market_world(0);
    let market = world
        .create_object_for_player("GLABlackMarket", 0, Vec3::ZERO)
        .unwrap();
    for _ in 0..29 {
        world.update_with_dt(1. / 30.);
    }
    assert_eq!(world.get_current_frame(), 29);
    assert_eq!(world.black_markets().peek_next_deposit(market), Some(30));
    assert!(world.transfer_object_to_player(market, 1).unwrap());
    assert_eq!(world.host_object(market).unwrap().owner_player_id, Some(1));
    assert_eq!(world.black_markets().peek_next_deposit(market), Some(59));
    for _ in 0..29 {
        world.update_with_dt(1. / 30.);
    }
    assert_eq!(world.get_current_frame(), 58);
    assert_eq!(world.get_player(1).unwrap().resources.supplies, 0);
    world.set_current_frame(59);
    world.update_black_market_deposits();
    assert_eq!(world.get_player(1).unwrap().resources.supplies, 30);
    assert_eq!(world.get_player(0).unwrap().resources.supplies, 0);
    assert_eq!(world.black_markets().peek_next_deposit(market), Some(89));
}

#[test]
fn black_market_capture_uses_authored_bonus_once_across_load() {
    use crate::save_load::{SnapshotBuilder, WorldSnapshot};

    let mut world = market_world(123);
    let market = world
        .create_object_for_player("GLABlackMarket", 0, Vec3::ZERO)
        .unwrap();
    world.set_current_frame(29);
    assert!(world.transfer_object_to_player(market, 1).unwrap());
    assert_eq!(world.get_player(1).unwrap().resources.supplies, 0);
    world.set_current_frame(59);
    world.update_black_market_deposits();
    assert_eq!(world.get_player(1).unwrap().resources.supplies, 30);

    let builder = SnapshotBuilder::new();
    let saved = builder
        .create_world_snapshot(&world)
        .unwrap()
        .to_bytes()
        .unwrap();
    let mut loaded = market_world(123);
    builder
        .restore_from_snapshot(&WorldSnapshot::from_bytes(&saved).unwrap(), &mut loaded)
        .unwrap();
    for game in [&mut world, &mut loaded] {
        game.set_current_frame(60);
        assert!(game.transfer_object_to_player(market, 0).unwrap());
        assert_eq!(game.get_player(0).unwrap().resources.supplies, 123);
        assert_eq!(game.black_markets().peek_next_deposit(market), Some(90));
        let text = game.black_markets().floating_texts.last().unwrap();
        assert!(text.is_capture_bonus);
        assert_eq!(text.amount, 123);
        game.set_current_frame(61);
        assert!(game.transfer_object_to_player(market, 1).unwrap());
        assert_eq!(game.get_player(1).unwrap().resources.supplies, 30);
        assert_eq!(game.black_markets().peek_next_deposit(market), Some(91));

        game.destroy_object(market).unwrap();
        game.process_destroy_list();
        assert!(game.host_object(market).is_none());
        assert_eq!(game.black_markets().peek_next_deposit(market), None);
        assert_eq!(game.oil_derricks(), &Default::default());
    }
}

#[test]
fn black_market_capture_legacy_save_preserves_deadline_without_owner_history() {
    use crate::save_load::{SnapshotBuilder, WorldSnapshot};

    let mut world = market_world(123);
    let market = world
        .create_object_for_player("GLABlackMarket", 0, Vec3::ZERO)
        .unwrap();
    world.set_current_frame(29);
    // Earlier records stored only the market timer, with no capture state.
    world.economy.income.oil_derricks.clear();
    let builder = SnapshotBuilder::new();
    let saved = builder
        .create_world_snapshot(&world)
        .unwrap()
        .to_bytes()
        .unwrap();
    let mut loaded = market_world(123);
    builder
        .restore_from_snapshot(&WorldSnapshot::from_bytes(&saved).unwrap(), &mut loaded)
        .unwrap();
    loaded.update_black_market_deposits();
    assert_eq!(loaded.get_player(0).unwrap().resources.supplies, 0);
    assert_eq!(loaded.black_markets().peek_next_deposit(market), Some(30));
    loaded.set_current_frame(30);
    loaded.update_black_market_deposits();
    assert_eq!(loaded.get_player(0).unwrap().resources.supplies, 30);
    assert_eq!(loaded.black_markets().peek_next_deposit(market), Some(60));
}

#[test]
fn authored_auto_deposit_signed_boost_scores_the_base_and_gates_display_only_cash() {
    for (actual, boost, expected_cash, score, text) in [
        ("Yes", -30, 100, 30, None),
        ("Yes", -35, 95, 30, None),
        ("No", 7, 100, 0, Some(37)),
    ] {
        let mut world = GameLogic::new();
        let ini = format!(
            "Object IncomeSource
              KindOf = STRUCTURE
              Body = ActiveBody BodyTag
                MaxHealth = 100
                InitialHealth = 100
              End
              Behavior = AutoDepositUpdate Income
                DepositTiming = 1000
                DepositAmount = 30
                UpgradedBoost = UpgradeType:Upgrade_AmericaSupplyLines Boost:{boost}
                ActualMoney = {actual}
              End
            End"
        );
        world
            .admit_object_ini_sources([("boost.ini".into(), ini)])
            .unwrap();
        let mut player = Player::new(0, Team::USA, "USA", true);
        player.resources.supplies = 100;
        player
            .add_completed_upgrade(crate::game_logic::host_upgrades::UPGRADE_AMERICA_SUPPLY_LINES);
        world.add_player(player);
        let source = world
            .create_object_for_player("IncomeSource", 0, Vec3::ZERO)
            .unwrap();
        world.set_current_frame(30);
        world.update_black_market_deposits();
        let owner = world.get_player(0).unwrap();
        assert_eq!(owner.resources.supplies, expected_cash);
        assert_eq!(owner.statistics.money_earned(), score);
        assert_eq!(owner.statistics.resources_collected, 0);
        assert_eq!(world.black_market_cash_total(), 0);
        let audio = world.events.economy_events.take_money_audio();
        assert_eq!(audio.len(), usize::from(boost == -35));
        if let Some(event) = audio.first() {
            assert_eq!(
                event.kind,
                crate::game_logic::host_economy_log::HostMoneyAudio::Deposit
            );
        }
        assert_eq!(
            world
                .black_markets()
                .floating_texts
                .last()
                .map(|t| t.amount),
            text
        );
        assert_eq!(world.black_markets().peek_next_deposit(source), Some(60));
    }
}

#[test]
fn authored_auto_deposit_scatter_uses_structure_geometry_and_client_stream() {
    for (kind, structure) in [("STRUCTURE", true), ("INFANTRY", false)] {
        let mut world = GameLogic::new();
        let ini = format!(
            "Object IncomeSource
              KindOf = {kind}
              Geometry = BOX
              GeometryMajorRadius = 41
              GeometryMinorRadius = 11
              GeometryHeight = 12
              Body = ActiveBody BodyTag
                MaxHealth = 100
                InitialHealth = 100
              End
              Behavior = AutoDepositUpdate Income
                DepositTiming = 1000
                DepositAmount = 30
              End
            End"
        );
        world
            .admit_object_ini_sources([("scatter.ini".into(), ini)])
            .unwrap();
        world.add_player(Player::new(0, Team::USA, "USA", true));
        let id = world
            .create_object_for_player("IncomeSource", 0, Vec3::new(90., 0., 80.))
            .unwrap();
        let origin = world.host_object(id).unwrap().get_position() + Vec3::Y * 10.;
        let mut expected = world.view.session_view.client_random.clone();
        // InGameUI's draw gate is after AutoDepositUpdate's client draws.
        for (frame, icons) in [(30, false), (60, true)] {
            let mut point = origin;
            if structure {
                point.x += expected.next_int(-12, 12) as f32;
                point.z += expected.next_int(-3, 3) as f32;
            }
            world.set_draw_icon_ui(icons);
            world.set_current_frame(frame);
            world.update_black_market_deposits();
            assert_eq!(world.view.session_view.client_random, expected);
            let display = world.black_markets();
            assert_eq!(
                display.floating_texts.last().map(|t| t.position),
                icons.then_some(point)
            );
        }
        assert_eq!(
            world.black_markets().geometry_scatter_applications,
            if structure { 2 } else { 0 }
        );
    }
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
        0,
        "AutoDepositUpdate is not initialized when a player-owned derrick is created"
    );

    world.set_current_frame(29);
    world.update_black_market_deposits();
    world.update_oil_derrick_deposits();
    assert_eq!(world.get_player(0).unwrap().resources.supplies, 0);

    world.set_current_frame(30);
    world.update_black_market_deposits();
    world.update_oil_derrick_deposits();
    assert_eq!(
        world.black_market_cash_total(),
        74,
        "both markets use DepositAmount 30 + authored boost 7; ActualMoney=Yes overrides the fake-name heuristic"
    );
    assert_eq!(world.oil_derrick_cash_total(), 59);
    assert_eq!(world.get_player(0).unwrap().resources.supplies, 133);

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
    assert_eq!(world.get_player(0).unwrap().resources.supplies, 266);
    world.set_draw_icon_ui(true);
    world.set_current_frame(90);
    world.update_black_market_deposits();
    world.update_oil_derrick_deposits();
    assert_eq!(counts(&world), (before.0 + 2, before.1 + 1));
    assert_eq!(world.get_player(0).unwrap().resources.supplies, 399);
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
        .definitions.templates
        .insert("TestHarvester".to_string(), harvester);

    let mut resource = ThingTemplate::new("TestGatherSupply");
    resource
        .add_kind_of(KindOf::Harvestable)
        .add_kind_of(KindOf::Resource)
        .set_health(100.0);
    game_logic
        .definitions.templates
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
            let ground_owner = game_logic.services.world_services.terrain();
            let ground_loan = crate::read_or_recover(ground_owner);
            let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                ground_loan.geometry(),
                game_logic.scenario.map_load.map_loaded,
                game_logic.battle.terrain.as_ref(),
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
                is_aircraft: collector.commands.object_type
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
            collector_after.targeting.target,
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
        chinook.docking.supply_truck_metadata = Some(crate::game_logic::SupplyTruckMetadata {
            max_boxes: 8,
            warehouse_scan_distance: 100.0,
            warehouse_delay_frames: 0,
            center_delay_frames: 0,
            upgraded_supply_boost: REGULAR_CHINOOK_UPGRADED_SUPPLY_BOOST,
        });
        game_logic
            .definitions.templates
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
        supply.docking.dock_kind = crate::game_logic::DockKind::SupplyCenter;
        game_logic
            .definitions.templates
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
        let frame = game_logic.timing.frame;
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
    truck.docking.supply_truck_metadata = Some(crate::game_logic::SupplyTruckMetadata {
        max_boxes: 4,
        warehouse_scan_distance: 700.0,
        warehouse_delay_frames: 0,
        center_delay_frames: 0,
        upgraded_supply_boost: 0,
    });
    game_logic.definitions.templates.insert(truck.name.clone(), truck);

    let mut supply = ThingTemplate::new("AmericaSupplyCenter");
    supply
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::SupplyCenter)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    // C++ AmericaSupplyCenter authors SupplyCenterDockUpdate (dock-approach
    // capacity keys on the parsed dock kind) — author it so the truck's
    // drop-off below actually runs instead of failing closed.
    supply.docking.dock_kind = crate::game_logic::DockKind::SupplyCenter;
    game_logic
        .definitions.templates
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
            .work.stored_resources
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
    warehouse.docking.dock_kind = DockKind::SupplyWarehouse;
    warehouse.docking.dock_starting_boxes = Some(10);
    logic.definitions.templates.insert(warehouse.name.clone(), warehouse);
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
        chinook.template_mut().docking.supply_truck_metadata = Some(SupplyTruckMetadata {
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
        chinook.work.supply.truck_state = SupplyTruckState::DockingWarehouse;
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
        .work.stored_resources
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
    truck.vision.sight_range = 200.0;
    truck.vision.shroud_clearing_range = 200.0;
    truck.docking.supply_truck_metadata = Some(SupplyTruckMetadata {
        max_boxes: 4,
        warehouse_scan_distance: 700.0,
        warehouse_delay_frames: 0,
        center_delay_frames: 0,
        upgraded_supply_boost: 0,
    });
    logic.definitions.templates.insert(truck.name.clone(), truck);

    let mut warehouse = ThingTemplate::new("FiniteWarehouse");
    warehouse
        .add_kind_of(KindOf::SupplySource)
        .set_health(100.0);
    warehouse.docking.dock_kind = DockKind::SupplyWarehouse;
    warehouse.docking.dock_starting_boxes = Some(10);
    logic.definitions.templates.insert(warehouse.name.clone(), warehouse);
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
        collector.work.supply.truck_state = SupplyTruckState::Regrouping;
        collector.work.supply.force_pending = true;
        collector.set_carried_supply_boxes(0);
        collector.stop_moving(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
    }

    // Admit this fixture's map before its first look, as load_map does.
    // Gathering samples this owner's visibility; no process-state cleanup.
    logic
        .services.world_services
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
    assert_eq!(after.targeting.target, Some(source));
    assert!(
        !after.work.supply.force_pending,
        "Wanting onEnter clears force"
    );
    assert_eq!(after.work.supply.truck_state, SupplyTruckState::Wanting);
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
    worker.docking.supply_truck_metadata = Some(SupplyTruckMetadata {
        max_boxes: 1,
        warehouse_scan_distance: 700.0,
        warehouse_delay_frames: 0,
        center_delay_frames: 0,
        upgraded_supply_boost: 8,
    });
    logic.definitions.templates.insert(worker.name.clone(), worker);

    let mut warehouse = ThingTemplate::new("FiniteWarehouse");
    warehouse
        .add_kind_of(KindOf::SupplySource)
        .set_health(100.0);
    warehouse.docking.dock_kind = DockKind::SupplyWarehouse;
    warehouse.docking.dock_starting_boxes = Some(4);
    logic.definitions.templates.insert(warehouse.name.clone(), warehouse);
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
        worker.work.supply.truck_state = SupplyTruckState::DockingWarehouse;
        assert!(!worker.test_weapon_condition(8));
    }

    let _ = logic.update_support_states(&[worker_id, source], 1.0 / 30.0);

    let worker = logic.host_object(worker_id).expect("worker after");
    assert!(
        worker.test_weapon_condition(8),
        "gathering GLA worker must arm WEAPONSET_MINE_CLEARING_DETAIL"
    );
}
