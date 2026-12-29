use super::*;

#[test]
fn command_center_radar_enables_player_has_radar() {
    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    ensure_test_command_center_template(&mut game_logic);
    // Radar comes only from an authored RadarUpgrade (RadarUpgrade.cpp:72-96),
    // granted at creation by GrantUpgradeCreate like AmericaCommandCenter.
    crate::game_logic::host_upgrade_rules::register_test_upgrade(
        &mut game_logic,
        "Upgrade_TestCommandCenterRadar",
        "OBJECT",
        0,
        1,
    );
    {
        let template = game_logic.definitions.templates.get_mut("TestCommandCenter").unwrap();
        template.vision.radar_upgrade_rules =
            Some(vec![crate::game_logic::host_radar::RadarUpgradeRules {
                triggered_by: vec!["Upgrade_TestCommandCenterRadar".into()],
                conflicts_with: vec![],
                removes_upgrades: vec![],
                fx_list: None,
                requires_all: false,
                disable_proof: false,
                valid: true,
            }]);
        template.upgrades.grant_upgrade_creates = vec![crate::game_logic::GrantUpgradeCreateMetadata {
            upgrade_name: "Upgrade_TestCommandCenterRadar".into(),
            exempt_under_construction: true,
        }];
    }

    // Before CC: no radar.
    game_logic.update_player_radar();
    let before = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.has_radar())
        .unwrap_or(true);
    assert!(!before, "player must not have radar without CommandCenter");
    assert_eq!(game_logic.host_radar().online_transitions, 0);
    assert!(!game_logic.host_radar().any_player_online);

    let cc_id = game_logic
        .create_object("TestCommandCenter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("command center");
    if let Some((obj, health_events)) = game_logic.host_object_and_health_events_mut(cc_id) {
        obj.set_status_under_construction(false);
        obj.work.construction.percent = 1.0;
    }

    game_logic.update_player_radar();
    let after = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| (p.has_radar(), p.radar_count))
        .expect("player");
    assert!(
        after.0,
        "player radar state must become true when CC present"
    );
    assert!(after.1 >= 1, "radar_count must reflect CC provider");
    assert_eq!(
        game_logic.host_radar().online_transitions,
        1,
        "radar online transition must be recorded"
    );
    assert!(game_logic.host_radar().any_player_online);
    assert!(
        game_logic.host_radar().max_provider_count >= 1,
        "provider count must be recorded"
    );

    // UI: forced off + script radar not hidden + local has_radar → radar online.
    game_logic.mission.cinematics.radar_forced = false;
    game_logic.mission.cinematics.radar_enabled = true;
    let ui = game_logic.update_ui_state(0);
    assert!(
        ui.radar_enabled,
        "minimap/radar UI online when local player has CC radar"
    );

    // Destroy CC → the Object leaves the world, so RadarUpgrade::onDelete
    // removes its radar from the Player.
    game_logic.destroy_object(cc_id).expect("destroy command center");
    game_logic.update_player_radar();
    let offline = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.has_radar())
        .unwrap_or(true);
    assert!(!offline, "radar offline when CC destroyed");
    assert_eq!(game_logic.host_radar().offline_transitions, 1);
    let ui_off = game_logic.update_ui_state(0);
    assert!(
        !ui_off.radar_enabled,
        "minimap/radar UI offline without provider (unless forced)"
    );
}

#[test]
fn radar_van_enables_player_has_radar() {
    use crate::game_logic::{KindOf, ThingTemplate};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::GLA);

    // C++ radar comes only from an authored RadarUpgrade (RadarUpgrade.cpp).
    crate::fixture_content::admit_fixture_objects(
        &mut game_logic,
        &[crate::fixture_content::FixtureObject::new("TestRadarVan")
            .kind_of("VEHICLE SELECTABLE")
            .health(300.0)
            .build_cost(500)
            .radar_provider()],
    );

    let van_id = game_logic
        .create_object_for_player("TestRadarVan", 2, Vec3::new(10.0, 0.0, 0.0))
        .expect("radar van");
    if let Some(obj) = game_logic.host_object_mut(van_id) {
        obj.set_status_under_construction(false);
        obj.work.construction.percent = 1.0;
    }

    game_logic.update_player_radar();
    assert!(
        game_logic
            .get_player_mut_by_team(Team::GLA)
            .map(|p| p.has_radar())
            .unwrap_or(false),
        "RadarVan residual must enable player has_radar"
    );
    assert!(game_logic.host_radar().online_transitions >= 1);
}

#[test]
fn fake_command_center_does_not_grant_radar() {
    use crate::game_logic::{KindOf, ThingTemplate};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::GLA);

    if !game_logic.definitions.templates.contains_key("FakeGLACommandCenter") {
        let mut t = ThingTemplate::new("FakeGLACommandCenter");
        t.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::CommandCenter)
            .add_kind_of(KindOf::Selectable)
            .set_health(500.0);
        game_logic
            .definitions.templates
            .insert("FakeGLACommandCenter".to_string(), t);
    }

    let fake_id = game_logic
        .create_object("FakeGLACommandCenter", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("fake cc");
    if let Some(obj) = game_logic.host_object_mut(fake_id) {
        obj.set_status_under_construction(false);
        obj.work.construction.percent = 1.0;
    }

    game_logic.update_player_radar();
    assert!(
        !game_logic
            .get_player_mut_by_team(Team::GLA)
            .map(|p| p.has_radar())
            .unwrap_or(true),
        "Fake CC must not enable radar residual"
    );
}

#[test]
fn black_market_deposits_cash_on_interval() {
    use crate::game_logic::host_black_market::{
        BLACK_MARKET_DEPOSIT_AMOUNT, BLACK_MARKET_DEPOSIT_INTERVAL_FRAMES,
    };
    use crate::game_logic::{KindOf, ThingTemplate};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::GLA);

    if !game_logic.definitions.templates.contains_key("TestBlackMarket") {
        let mut t = ThingTemplate::new("TestBlackMarket");
        t.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::FSBlackMarket)
            .add_kind_of(KindOf::Selectable)
            .set_health(1000.0)
            .set_cost(2000, 0);
        game_logic
            .definitions.templates
            .insert("TestBlackMarket".to_string(), t);
    }

    let market_id = game_logic
        .create_object("TestBlackMarket", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("black market");
    // Ensure constructed (create_object may leave under-construction off for tests).
    if let Some(obj) = game_logic.host_object_mut(market_id) {
        obj.set_status_under_construction(false);
    }

    let cash_before = game_logic
        .get_player_mut_by_team(Team::GLA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);

    // First schedule is current_frame + interval on first observe.
    game_logic.timing.frame = 0;
    game_logic.update_black_market_deposits();
    assert_eq!(game_logic.black_markets().deposits, 0);
    let mid = game_logic
        .get_player_mut_by_team(Team::GLA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(mid, cash_before, "no deposit before interval");

    game_logic.timing.frame = BLACK_MARKET_DEPOSIT_INTERVAL_FRAMES;
    game_logic.update_black_market_deposits();

    let cash_after = game_logic
        .get_player_mut_by_team(Team::GLA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        cash_after,
        cash_before.saturating_add(BLACK_MARKET_DEPOSIT_AMOUNT),
        "black market must deposit residual ${BLACK_MARKET_DEPOSIT_AMOUNT}"
    );
    assert_eq!(game_logic.black_markets().deposits, 1);
    assert_eq!(
        game_logic.black_markets().cash_total,
        BLACK_MARKET_DEPOSIT_AMOUNT
    );
    // AutoDeposit floating cash text (GUI:AddCash @ +Z10).
    assert!(
        game_logic.black_markets().floating_texts_total >= 1,
        "black market deposit must spawn floating cash text residual"
    );
    let bm_ft = game_logic
        .black_markets()
        .floating_texts
        .last()
        .expect("black market floating text");
    assert_eq!(bm_ft.amount, BLACK_MARKET_DEPOSIT_AMOUNT);
    assert_eq!(bm_ft.text_key, "GUI:AddCash");
    assert_eq!(bm_ft.color_rgba.3, 230);
    assert!((bm_ft.position.y - 10.0).abs() < 0.01);

    // Second interval deposit.
    game_logic.timing.frame = BLACK_MARKET_DEPOSIT_INTERVAL_FRAMES * 2;
    game_logic.update_black_market_deposits();
    assert_eq!(game_logic.black_markets().deposits, 2);
    assert_eq!(
        game_logic.black_markets().cash_total,
        BLACK_MARKET_DEPOSIT_AMOUNT * 2
    );

    // Fake black market residual-skip.
    if !game_logic.definitions.templates.contains_key("FakeGLABlackMarket") {
        let mut t = ThingTemplate::new("FakeGLABlackMarket");
        t.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::FSBlackMarket)
            .set_health(500.0);
        game_logic
            .definitions.templates
            .insert("FakeGLABlackMarket".to_string(), t);
    }
    let fake_id = game_logic
        .create_object("FakeGLABlackMarket", Team::GLA, Vec3::new(50.0, 0.0, 0.0))
        .expect("fake market");
    if let Some(obj) = game_logic.host_object_mut(fake_id) {
        obj.set_status_under_construction(false);
    }
    let deposits_before_fake = game_logic.black_markets().deposits;
    game_logic.timing.frame = BLACK_MARKET_DEPOSIT_INTERVAL_FRAMES * 3;
    game_logic.update_black_market_deposits();
    // Real market deposits again; fake must not add an extra deposit beyond real's schedule.
    // Real market was due at frame 180 as well → deposits becomes 3.
    assert_eq!(
        game_logic.black_markets().deposits,
        deposits_before_fake + 1,
        "fake black market must not deposit cash"
    );
}

#[test]
fn oil_derrick_deposits_cash_on_interval() {
    use crate::game_logic::host_oil_derrick::{
        OIL_DERRICK_DEPOSIT_AMOUNT, OIL_DERRICK_DEPOSIT_INTERVAL_FRAMES,
        OIL_DERRICK_INITIAL_CAPTURE_BONUS, OIL_DERRICK_SUPPLY_LINES_BOOST,
    };
    use crate::game_logic::host_upgrades::UPGRADE_AMERICA_SUPPLY_LINES;
    use crate::game_logic::{KindOf, ThingTemplate};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);
    // Distinct player color for floating text residual honesty.
    if let Some(p) = game_logic.get_player_mut_by_team(Team::USA) {
        p.color_rgb = (0, 120, 255);
    }

    if !game_logic.definitions.templates.contains_key("TestOilDerrick") {
        let mut t = ThingTemplate::new("TestOilDerrick");
        t.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::Selectable)
            .set_health(2000.0)
            .set_cost(0, 0);
        game_logic.definitions.templates.insert("TestOilDerrick".to_string(), t);
    }

    // Spawn neutral (map residual), then capture to USA.
    let derrick_id = game_logic
        .create_object("TestOilDerrick", Team::Neutral, Vec3::new(0.0, 0.0, 0.0))
        .expect("oil derrick");
    if let Some(obj) = game_logic.host_object_mut(derrick_id) {
        obj.set_status_under_construction(false);
    }

    let cash_before = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);

    // Neutral residual-skip.
    game_logic.timing.frame = 0;
    game_logic.update_oil_derrick_deposits();
    assert_eq!(game_logic.oil_derricks().deposits(), 0);
    assert_eq!(game_logic.oil_derricks().capture_bonuses(), 0);
    let mid = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(mid, cash_before, "neutral derrick must not deposit");

    // AutoDepositUpdate.cpp:126-137 arms the initial bonus while neutral.
    game_logic.timing.frame = OIL_DERRICK_DEPOSIT_INTERVAL_FRAMES;
    game_logic.update_oil_derrick_deposits();
    assert_eq!(game_logic.oil_derricks().deposits(), 0);
    let capture_frame = game_logic.timing.frame + 1;
    // Capture by USA after the first due update.
    if let Some((obj, ownership_events, fixture_partition_obj)) =
        game_logic.host_object_ownership_partition_mut(derrick_id)
    {
        // C++ capture changes the controlling Player (Player id 0 is USA here).
        obj.set_team_and_owner_with_partition_owner(
            Team::USA,
            Some(0),
            ownership_events,
            fixture_partition_obj,
        );
    }
    game_logic.timing.frame = capture_frame;
    game_logic.update_oil_derrick_deposits();
    let after_capture = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        after_capture,
        cash_before.saturating_add(OIL_DERRICK_INITIAL_CAPTURE_BONUS),
        "capture must award residual ${OIL_DERRICK_INITIAL_CAPTURE_BONUS}"
    );
    assert!(
        game_logic.oil_derricks().capture_bonuses() == 1,
        "oil derrick capture bonus counter"
    );
    // Capture bonus floating text.
    assert!(
        game_logic.oil_derricks().floating_texts_total() > 0,
        "capture bonus must spawn floating cash text residual"
    );
    let capture_ft = game_logic
        .oil_derricks()
        .floating_texts
        .iter()
        .find(|t| t.is_capture_bonus)
        .expect("capture floating text");
    assert_eq!(capture_ft.amount, OIL_DERRICK_INITIAL_CAPTURE_BONUS);
    assert_eq!(capture_ft.text_key, "GUI:AddCash");
    assert_eq!(capture_ft.color_rgba, (0, 120, 255, 230));
    assert_eq!(capture_ft.position, Vec3::Y * 10.);
    // Periodic deposit not yet due (rescheduled after capture).
    assert_eq!(game_logic.oil_derricks().deposits(), 0);

    // Second capture-bonus call residual-skip.
    game_logic.update_oil_derrick_deposits();
    let after_dup = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(after_dup, after_capture, "capture bonus once only");

    // Periodic deposit after interval.
    game_logic.timing.frame = capture_frame + OIL_DERRICK_DEPOSIT_INTERVAL_FRAMES;
    game_logic.update_oil_derrick_deposits();
    let after_deposit = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        after_deposit,
        after_capture.saturating_add(OIL_DERRICK_DEPOSIT_AMOUNT),
        "oil derrick must deposit residual ${OIL_DERRICK_DEPOSIT_AMOUNT}"
    );
    assert!(
        game_logic.oil_derricks().deposits() >= 1,
        "oil derrick deposit counter"
    );
    assert_eq!(game_logic.oil_derricks().deposits, 1);
    assert_eq!(
        game_logic.oil_derrick_cash_total(),
        OIL_DERRICK_DEPOSIT_AMOUNT
    );
    assert_eq!(
        game_logic.oil_derrick_capture_bonus_cash_total(),
        OIL_DERRICK_INITIAL_CAPTURE_BONUS
    );
    assert_eq!(game_logic.oil_derrick_supply_lines_boost_cash_total(), 0);

    // Second interval.
    game_logic.timing.frame = capture_frame + OIL_DERRICK_DEPOSIT_INTERVAL_FRAMES * 2;
    game_logic.update_oil_derrick_deposits();
    assert_eq!(game_logic.oil_derricks().deposits, 2);
    assert_eq!(
        game_logic.oil_derrick_cash_total(),
        OIL_DERRICK_DEPOSIT_AMOUNT * 2
    );

    // SupplyLines UpgradedBoost: +20 per deposit.
    if let Some(p) = game_logic.get_player_mut_by_team(Team::USA) {
        p.unlock_science(UPGRADE_AMERICA_SUPPLY_LINES);
    }
    game_logic.timing.frame = capture_frame + OIL_DERRICK_DEPOSIT_INTERVAL_FRAMES * 3;
    game_logic.update_oil_derrick_deposits();
    assert_eq!(game_logic.oil_derricks().deposits, 3);
    assert_eq!(
        game_logic.oil_derrick_cash_total(),
        OIL_DERRICK_DEPOSIT_AMOUNT * 2
            + OIL_DERRICK_DEPOSIT_AMOUNT
            + OIL_DERRICK_SUPPLY_LINES_BOOST
    );
    assert_eq!(
        game_logic.oil_derrick_supply_lines_boost_cash_total(),
        OIL_DERRICK_SUPPLY_LINES_BOOST
    );
    assert!(game_logic.oil_derrick_supply_lines_boost_cash_total() > 0);
    let deposit_ft = game_logic
        .oil_derricks()
        .floating_texts
        .iter()
        .rev()
        .find(|t| !t.is_capture_bonus)
        .expect("deposit floating text");
    assert_eq!(
        deposit_ft.amount,
        OIL_DERRICK_DEPOSIT_AMOUNT + OIL_DERRICK_SUPPLY_LINES_BOOST
    );
    assert_eq!(deposit_ft.text, "+$220");
}

#[test]
fn supply_drop_zone_credits_cash_on_interval() {
    use crate::game_logic::host_deliver_payload::{
        CARGO_PLANE_APPROACH_DELAY_FRAMES, CARGO_PLANE_DOOR_DELAY_FRAMES,
        CARGO_PLANE_PREFERRED_HEIGHT, HostCargoPlaneFlightPhase, HostDeliverPayloadKind,
        SUPPLY_DROP_DROP_DELAY_FRAMES, SUPPLY_DROP_PAYLOAD_COUNT,
        SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE,
    };
    use crate::game_logic::host_supply_drop_zone::{
        SUPPLY_DROP_ZONE_DROP_CASH, SUPPLY_DROP_ZONE_DROP_CASH_WITH_SUPPLY_LINES,
        SUPPLY_DROP_ZONE_INTERVAL_FRAMES,
    };
    use crate::game_logic::host_upgrades::UPGRADE_AMERICA_SUPPLY_LINES;
    use crate::game_logic::{KindOf, ThingTemplate};

    let kind = HostDeliverPayloadKind::SupplyDropZoneCrate;
    // Run DropDelay stagger from first item frame through last item frame.
    let run_stagger = |gl: &mut GameLogic, activate: u32| {
        let first = kind.item_drop_frame(activate, 0);
        let last = kind.mission_complete_frame(activate);
        for f in first..=last {
            gl.timing.frame = f;
            gl.update_deliver_payloads();
        }
    };

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);

    if !game_logic.definitions.templates.contains_key("TestSupplyDropZone") {
        let mut t = ThingTemplate::new("TestSupplyDropZone");
        t.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::Selectable)
            .set_health(1000.0)
            .set_cost(2500, 0);
        game_logic
            .definitions.templates
            .insert("TestSupplyDropZone".to_string(), t);
    }

    let zone_id = game_logic
        .create_object("TestSupplyDropZone", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("supply drop zone");
    if let Some(obj) = game_logic.host_object_mut(zone_id) {
        obj.set_status_under_construction(false);
    }

    let cash_before = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    let objects_with_plane = game_logic.host_objects().registered_len() + 1;

    // First observation schedules without flight (C++ m_nextCreationFrame == 0).
    game_logic.timing.frame = 0;
    game_logic.update_supply_drop_zone_drops();
    game_logic.update_deliver_payloads();
    assert_eq!(game_logic.supply_drop_zone_drops(), 0);
    assert_eq!(game_logic.supply_drop_zone_cash_total(), 0);
    assert_eq!(game_logic.supply_drop_zone_flights(), 0);
    let mid = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(mid, cash_before, "no cash before first interval");

    // OCL due at 3600: queues cargo flight, no cash / crates yet.
    let activate = SUPPLY_DROP_ZONE_INTERVAL_FRAMES;
    game_logic.timing.frame = activate;
    game_logic.update_supply_drop_zone_drops();
    assert!(
        game_logic.supply_drop_zone_flights() > 0,
        "OCL must start cargo flight residual"
    );
    assert_eq!(game_logic.supply_drop_zone_flights(), 1);
    assert!(
        game_logic
            .host_deliver_payloads()
            .pending_of_kind(HostDeliverPayloadKind::SupplyDropZoneCrate)
            .len()
            == 1,
        "DeliverPayload cargo mission must be inbound"
    );
    // CreateAtEdge residual: edge spawn at PreferredHeight on queue.
    assert!(
        game_logic
            .host_deliver_payloads()
            .create_at_edge_spawns
            >= 1,
        "CreateAtEdge cargo plane residual must spawn on queue"
    );
    let flight0 = game_logic
        .host_deliver_payloads()
        .cargo_flights_snapshot()
        .into_iter()
        .next()
        .expect("cargo flight residual");
    assert_eq!(flight0.phase, HostCargoPlaneFlightPhase::EdgeSpawn);
    assert!((flight0.current_pos.y - CARGO_PLANE_PREFERRED_HEIGHT).abs() < 0.01);
    assert_eq!(flight0.transport_template, "AmericaJetCargoPlane");
    assert_eq!(flight0.model_name, "AVCargoPln");
    assert_eq!(game_logic.supply_drop_zone_drops(), 0);
    assert_eq!(game_logic.supply_drop_zone_cash_total(), 0);
    assert_eq!(
        game_logic.host_objects().registered_len(),
        objects_with_plane,
        "no crates before approach delay"
    );
    let after_queue = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(after_queue, cash_before, "no cash during cargo approach");
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "CargoPlaneApproach"),
        "flight queue must emit CargoPlaneApproach audio"
    );

    // One frame before first item (approach + door delay residual): no crates.
    let first_item = kind.item_drop_frame(activate, 0);
    assert_eq!(
        first_item,
        activate + CARGO_PLANE_APPROACH_DELAY_FRAMES + CARGO_PLANE_DOOR_DELAY_FRAMES
    );
    game_logic.timing.frame = first_item - 1;
    game_logic.update_deliver_payloads();
    assert_eq!(
        game_logic.host_objects().registered_len(),
        objects_with_plane,
        "still no crates one frame before first DropDelay item"
    );

    // First item only: 1 crate, no bulk BuildingPickup cash yet.
    game_logic.timing.frame = first_item;
    game_logic.update_deliver_payloads();
    assert_eq!(
        game_logic.host_objects().registered_len(),
        objects_with_plane + 1,
        "first DropDelay item must spawn one crate"
    );
    let mid_stagger_cash = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        mid_stagger_cash, cash_before,
        "no bulk BuildingPickup cash until final DropDelay item"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "SupplyDropZoneDrop"),
        "first item must queue SupplyDropZoneDrop audio"
    );

    // Advance remaining stagger items → full spawn + BuildingPickup cash.
    let last_item = kind.mission_complete_frame(activate);
    assert_eq!(
        last_item,
        first_item + (SUPPLY_DROP_PAYLOAD_COUNT - 1) * SUPPLY_DROP_DROP_DELAY_FRAMES
    );
    for f in (first_item + 1)..=last_item {
        game_logic.timing.frame = f;
        game_logic.update_deliver_payloads();
    }
    let after_drop = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        after_drop,
        cash_before.saturating_add(SUPPLY_DROP_ZONE_DROP_CASH),
        "supply drop zone must credit residual ${SUPPLY_DROP_ZONE_DROP_CASH} on final item"
    );
    assert!(
        game_logic.supply_drop_zone_drops() > 0
            && game_logic.supply_drop_zone_cash_total() > 0,
        "supply drop zone residual cash path"
    );
    assert_eq!(
        game_logic.host_deliver_payloads().payload_spawned_total,
        SUPPLY_DROP_PAYLOAD_COUNT,
        "DeliverPayload cargo path must spawn the full stagger"
    );
    assert_eq!(
        game_logic.host_deliver_payloads().cash_credited_total,
        SUPPLY_DROP_ZONE_DROP_CASH,
        "DeliverPayload cargo path must credit the crate cash"
    );
    assert!(
        game_logic.host_deliver_payloads().stagger_items_total >= SUPPLY_DROP_PAYLOAD_COUNT,
        "DropDelay must stagger the crate items"
    );
    assert_eq!(game_logic.supply_drop_zone_drops(), 1);
    assert_eq!(
        game_logic.supply_drop_zone_cash_total(),
        SUPPLY_DROP_ZONE_DROP_CASH
    );
    assert_eq!(game_logic.supply_drop_zones().drops, 1);
    assert_eq!(
        game_logic.host_objects().registered_len(),
        objects_with_plane + SUPPLY_DROP_PAYLOAD_COUNT as usize,
        "must spawn residual SupplyDropZoneCrate count"
    );

    let completed = game_logic
        .host_deliver_payloads()
        .completed_of_kind(HostDeliverPayloadKind::SupplyDropZoneCrate);
    assert_eq!(completed.len(), 1);
    assert_eq!(
        completed[0].spawned_payload_ids.len(),
        SUPPLY_DROP_PAYLOAD_COUNT as usize
    );
    assert_eq!(completed[0].items_dropped, SUPPLY_DROP_PAYLOAD_COUNT);
    assert_eq!(completed[0].max_attempts, 4);
    assert_eq!(completed[0].transport_template, "AmericaJetCargoPlane");
    assert_eq!(completed[0].put_in_container, "AmericaCrateParachute");
    for id in &completed[0].spawned_payload_ids {
        let obj = game_logic.host_object(*id).expect("spawned crate");
        assert_eq!(obj.team, Team::USA);
        assert!(
            obj.thing().template.name == SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE
                || obj.thing().template.name.contains("Crate")
                || obj.thing().template.name.contains("SupplyDrop"),
            "spawned residual crate template, got {}",
            obj.thing().template.name
        );
        // AmericaCrateParachute residual: elevated spawn (PreferredHeight + DropOffset).
        assert!(
            obj.is_parachuting() || obj.get_position().y <= 0.5,
            "spawned crate must parachute or have landed, y={}",
            obj.get_position().y
        );
        if obj.is_parachuting() {
            assert!(
                obj.get_position().y > 50.0,
                "airborne crate residual drop height, got y={}",
                obj.get_position().y
            );
        }
    }

    // Tick AmericaCrateParachute residual until crates land (OpenDist + sink).
    let payload_ids = completed[0].spawned_payload_ids.clone();
    for _ in 0..80 {
        for id in &payload_ids {
            game_logic.tick_crate_parachute(*id);
        }
        if payload_ids.iter().all(|id| {
            game_logic
                .host_object(*id)
                .map(|o| !o.is_parachuting() && o.get_position().y <= 0.5)
                .unwrap_or(true)
        }) {
            break;
        }
    }
    assert!(
        game_logic.host_deliver_payloads().crate_parachute_opens >= 1
            && game_logic.host_deliver_payloads().crate_parachute_lands >= 1,
        "AmericaCrateParachute must open and land"
    );
    assert!(
        game_logic.host_deliver_payloads().crate_bone_attach_builds >= 1,
        "AmericaCrateParachute must build the PARA_COG bone attach residual"
    );
    assert!(
        game_logic.host_deliver_payloads().create_at_edge_spawns >= 1
            && game_logic.host_deliver_payloads().delivery_band_entries >= 1,
        "CreateAtEdge cargo plane must enter the DeliveryDistance band"
    );
    for id in &payload_ids {
        let obj = game_logic.host_object(*id).expect("landed crate");
        assert!(
            !obj.is_parachuting(),
            "crate must clear parachuting on land"
        );
        assert!(
            obj.get_position().y <= 0.5,
            "crate must land at ground residual, y={}",
            obj.get_position().y
        );
    }

    // Second interval: queue flight then complete full DropDelay stagger.
    let activate2 = SUPPLY_DROP_ZONE_INTERVAL_FRAMES * 2;
    game_logic.timing.frame = activate2;
    game_logic.update_supply_drop_zone_drops();
    assert_eq!(game_logic.supply_drop_zone_flights(), 2);
    run_stagger(&mut game_logic, activate2);
    assert_eq!(game_logic.supply_drop_zone_drops(), 2);
    assert_eq!(
        game_logic.supply_drop_zone_cash_total(),
        SUPPLY_DROP_ZONE_DROP_CASH * 2
    );

    // SupplyLines residual: next drop is $1650 (base + 6×25).
    if let Some(player) = game_logic.get_player_mut_by_team(Team::USA) {
        player.unlock_science(UPGRADE_AMERICA_SUPPLY_LINES);
        assert!(
            player.has_unlocked_upgrade(UPGRADE_AMERICA_SUPPLY_LINES),
            "test setup: SupplyLines must be unlocked"
        );
    }

    let cash_before_sl = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    let activate3 = SUPPLY_DROP_ZONE_INTERVAL_FRAMES * 3;
    game_logic.timing.frame = activate3;
    game_logic.update_supply_drop_zone_drops();
    run_stagger(&mut game_logic, activate3);
    let after_sl = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        after_sl,
        cash_before_sl.saturating_add(SUPPLY_DROP_ZONE_DROP_CASH_WITH_SUPPLY_LINES),
        "with SupplyLines drop must credit residual ${SUPPLY_DROP_ZONE_DROP_CASH_WITH_SUPPLY_LINES}"
    );
    assert_eq!(
        game_logic.supply_drop_zone_supply_lines_boost_cash_total(),
        SUPPLY_DROP_ZONE_DROP_CASH_WITH_SUPPLY_LINES - SUPPLY_DROP_ZONE_DROP_CASH
    );
}

#[test]
fn supply_drop_zone_skips_under_construction_and_neutral() {
    use crate::game_logic::host_supply_drop_zone::SUPPLY_DROP_ZONE_INTERVAL_FRAMES;
    use crate::game_logic::{KindOf, ThingTemplate};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);

    if !game_logic.definitions.templates.contains_key("AmericaSupplyDropZone") {
        let mut t = ThingTemplate::new("AmericaSupplyDropZone");
        t.add_kind_of(KindOf::Structure).set_health(1000.0);
        game_logic
            .definitions.templates
            .insert("AmericaSupplyDropZone".to_string(), t);
    }

    // Under construction USA zone.
    let uc_id = game_logic
        .create_object("AmericaSupplyDropZone", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("uc zone");
    if let Some(obj) = game_logic.host_object_mut(uc_id) {
        obj.set_status_under_construction(true);
    }

    // Neutral constructed zone.
    let neutral_id = game_logic
        .create_object(
            "AmericaSupplyDropZone",
            Team::Neutral,
            Vec3::new(50.0, 0.0, 0.0),
        )
        .expect("neutral zone");
    if let Some(obj) = game_logic.host_object_mut(neutral_id) {
        obj.set_status_under_construction(false);
    }

    let cash_before = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);

    game_logic.timing.frame = 0;
    game_logic.update_supply_drop_zone_drops();
    game_logic.timing.frame = SUPPLY_DROP_ZONE_INTERVAL_FRAMES;
    game_logic.update_supply_drop_zone_drops();

    let cash_after = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        cash_after, cash_before,
        "under-construction / neutral supply drop zone must not credit cash"
    );
    assert_eq!(game_logic.supply_drop_zone_drops(), 0);
    assert_eq!(game_logic.supply_drop_zone_cash_total(), 0);
}

#[test]
fn oil_derrick_skips_under_construction() {
    use crate::game_logic::host_oil_derrick::OIL_DERRICK_DEPOSIT_INTERVAL_FRAMES;
    use crate::game_logic::{KindOf, ThingTemplate};

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::USA);

    if !game_logic.definitions.templates.contains_key("TestOilDerrick") {
        let mut t = ThingTemplate::new("TestOilDerrick");
        t.add_kind_of(KindOf::Structure).set_health(2000.0);
        game_logic.definitions.templates.insert("TestOilDerrick".to_string(), t);
    }

    let derrick_id = game_logic
        .create_object("TestOilDerrick", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("oil derrick");
    if let Some(obj) = game_logic.host_object_mut(derrick_id) {
        obj.set_status_under_construction(true);
    }

    let cash_before = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);

    game_logic.timing.frame = OIL_DERRICK_DEPOSIT_INTERVAL_FRAMES;
    game_logic.update_oil_derrick_deposits();
    let cash_after = game_logic
        .get_player_mut_by_team(Team::USA)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        cash_after, cash_before,
        "under-construction oil derrick must not deposit"
    );
    assert_eq!(game_logic.oil_derricks().deposits(), 0);
    assert_eq!(game_logic.oil_derricks().capture_bonuses(), 0);
}

#[test]
fn hacker_internet_center_deposits_cash() {
    use crate::game_logic::host_hacker_income::{
        HACKER_CASH_INTERVAL_FAST_FRAMES, HACKER_CASH_REGULAR,
    };
    use crate::game_logic::{
        ContainAdmission, ContainModuleKind, ContainModuleMetadata, HackInternetAIUpdateMetadata,
        KindOf, ThingTemplate,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_player_for_team(&mut game_logic, Team::China);

    if !game_logic.definitions.templates.contains_key("TestHacker") {
        let mut t = ThingTemplate::new("TestHacker");
        t.add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::MoneyHacker)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0)
            .set_cost(200, 0);
        t.transport.transport_slot_count = Some(1);
        t.powers.hack_internet_ai_update = Some(HackInternetAIUpdateMetadata {
            unpack_time_frames: 219,
            pack_time_frames: 154,
            cash_update_delay_frames: 60,
            cash_update_delay_fast_frames: 54,
            regular_cash_amount: HACKER_CASH_REGULAR,
            veteran_cash_amount: 6,
            elite_cash_amount: 8,
            heroic_cash_amount: 10,
            xp_per_cash_update: 1.0,
            pack_unpack_variation_factor: 0.5,
        });
        game_logic.definitions.templates.insert("TestHacker".to_string(), t);
    }
    if !game_logic.definitions.templates.contains_key("TestInternetCenter") {
        let mut t = ThingTemplate::new("TestInternetCenter");
        t.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::FSInternetCenter)
            .add_kind_of(KindOf::Selectable)
            .set_health(2000.0)
            .set_cost(2500, 0);
        t.transport.contain_module = ContainModuleMetadata {
            kind: ContainModuleKind::InternetHack,
            slots: Some(8),
            admission: ContainAdmission::MoneyHackerOnly,
            ..Default::default()
        };
        game_logic
            .definitions.templates
            .insert("TestInternetCenter".to_string(), t);
    }

    let ic_id = game_logic
        .create_object("TestInternetCenter", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("internet center");
    if let Some(obj) = game_logic.host_object_mut(ic_id) {
        obj.set_status_under_construction(false);
    }

    let hacker_id = game_logic
        .create_object("TestHacker", Team::China, Vec3::new(1.0, 0.0, 0.0))
        .expect("hacker");
    // Place the exact typed passenger inside the exact parsed containment
    // contract. A mere `contained_by` link is intentionally insufficient.
    assert!(
        game_logic
            .host_object_mut(ic_id)
            .expect("Internet Center")
            .add_occupant(hacker_id)
    );
    let ai_entry_frame = game_logic.timing.frame;
    if let Some((obj, fixture_partition_obj)) = game_logic.host_object_and_partition_mut(hacker_id)
    {
        obj.set_contained_by_with_partition_owner(Some(ic_id), true, fixture_partition_obj);
        obj.set_ai_state(
            AIState::Docked,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    let cash_before = game_logic
        .get_player_mut_by_team(Team::China)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);

    let expected_rng = game_engine::common::random_value::SessionRandom::from_state(
        game_logic.timing.logic_random.snapshot(),
    );
    let expected_unpack_frames = (219.0 * expected_rng.next_real(0.5, 1.5)) as u32;

    game_logic.timing.frame = 0;
    game_logic
        .update_hacker_income()
        .expect("receiving AI operation succeeds");
    assert!(
        game_logic.hacker_income().is_hacking(hacker_id),
        "hacker in IC must auto-start residual hacking"
    );
    assert_eq!(
        game_logic.timing.logic_random.seed_words(),
        expected_rng.seed_words(),
        "IC auto-unpack with PackUnpackVariationFactor=0.5 must consume one logic-RNG draw"
    );
    assert_eq!(
        game_logic.hacker_income().peek_pack_until(hacker_id),
        Some(expected_unpack_frames),
        "IC unpack duration must match C++ UnpackTime * GameLogicRandomValueReal(0.5, 1.5)"
    );
    let mid = game_logic
        .get_player_mut_by_team(Team::China)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(mid, cash_before, "no deposit before fast interval");
    let first = expected_unpack_frames + HACKER_CASH_INTERVAL_FAST_FRAMES + 1;
    game_logic.timing.frame = first - 1;
    game_logic
        .update_hacker_income()
        .expect("receiving AI operation succeeds");
    assert_eq!(
        game_logic
            .get_player_mut_by_team(Team::China)
            .map(|p| p.resources.supplies)
            .unwrap_or(0),
        cash_before,
        "C++ UNPACKING then fast delay before first cash"
    );
    game_logic.timing.frame = first;
    game_logic
        .update_hacker_income()
        .expect("receiving AI operation succeeds");
    let cash_after = game_logic
        .get_player_mut_by_team(Team::China)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    assert_eq!(
        cash_after,
        cash_before.saturating_add(HACKER_CASH_REGULAR),
        "internet center hacker must deposit residual ${HACKER_CASH_REGULAR}"
    );
    assert_eq!(
        game_logic
            .get_player_mut_by_team(Team::China)
            .map(|p| p.statistics.money_earned())
            .unwrap_or(0),
        HACKER_CASH_REGULAR
    );
    assert_eq!(game_logic.hacker_deposits(), 1);
    assert_eq!(game_logic.hacker_income().internet_center_deposits(), 1);
    assert_eq!(game_logic.hacker_cash_total(), HACKER_CASH_REGULAR);

    // Second fast interval after unpack, again with the following update.
    game_logic.timing.frame = first + HACKER_CASH_INTERVAL_FAST_FRAMES + 1;
    game_logic
        .update_hacker_income()
        .expect("receiving AI operation succeeds");
    assert_eq!(game_logic.hacker_deposits(), 2);
    assert_eq!(
        game_logic.hacker_cash_total(),
        HACKER_CASH_REGULAR * 2
    );
}

#[test]
fn oil_derrick_early_capture_restarts_clock_and_later_gain_pays_once_across_load() {
    use crate::save_load::{SnapshotBuilder, WorldSnapshot};

    fn fixture() -> GameLogic {
        let mut world = GameLogic::new();
        for team in [Team::USA, Team::China, Team::Neutral] {
            ensure_test_player_for_team(&mut world, team);
        }
        world.admit_object_ini_sources([("derrick.ini".into(), r#"
Object CustomWell
  KindOf = STRUCTURE TECH_BUILDING
  Body = ActiveBody BodyTag
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = AutoDepositUpdate Income
    DepositTiming = 1000
    DepositAmount = 50
    InitialCaptureBonus = 123
  End
End
"#.into())]).unwrap();
        world
    }
    let mut live = fixture();
    let id = live
        .create_object("CustomWell", Team::Neutral, Vec3::new(45., 0., 45.))
        .expect("the map places a neutral derrick before ownership changes");
    let usa = live.host_default_team_id(0).unwrap();
    let china = live.host_default_team_id(1).unwrap();
    assert_eq!(live.oil_derricks().peek_next_deposit(id), Some(30));

    // A capture before the first update resets the deadline without income.
    live.timing.frame = 29;
    assert!(live.set_host_object_team(id, usa).unwrap());
    assert_eq!(live.oil_derricks().peek_next_deposit(id), Some(59));
    live.timing.frame = 30;
    live.update_oil_derrick_deposits();
    assert_eq!(live.get_player(0).unwrap().resources.supplies, 100_000);
    live.timing.frame = 59;
    live.update_oil_derrick_deposits();
    assert_eq!(live.get_player(0).unwrap().resources.supplies, 100_050);
    assert_eq!(live.oil_derricks().capture_bonuses(), 0);

    let builder = SnapshotBuilder::new();
    let saved = builder.create_world_snapshot(&live).unwrap();
    let decoded = WorldSnapshot::from_bytes(&saved.to_bytes().unwrap()).unwrap();
    let mut loaded = fixture();
    builder.restore_from_snapshot(&decoded, &mut loaded).unwrap();
    for world in [&mut live, &mut loaded] {
        world.timing.frame = 60;
        world.update_oil_derrick_deposits();
        assert_eq!(world.get_player(0).unwrap().resources.supplies, 100_050);
        assert!(world.set_host_object_team(id, china).unwrap());
        // Capture credits immediately, before the economy tick.
        assert_eq!(world.get_player(1).unwrap().resources.supplies, 100_123);
        assert_eq!(world.oil_derricks().peek_next_deposit(id), Some(90));
        world.timing.frame = 61;
        assert!(world.set_host_object_team(id, usa).unwrap());
        assert_eq!(world.oil_derricks().peek_next_deposit(id), Some(91));
        world.update_oil_derrick_deposits();
        assert_eq!(world.oil_derricks().capture_bonuses(), 1);
        assert_eq!(world.get_player(0).unwrap().resources.supplies, 100_050);
    }
}
