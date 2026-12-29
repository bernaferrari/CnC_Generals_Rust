use super::*;

#[test]
fn pilot_recrew_rejects_manned_vehicle() {
    use crate::command_system::{CommandType, GameCommand};

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);

    let mut pilot_tpl = ThingTemplate::new("TestPilot");
    pilot_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    game_logic
        .definitions.templates
        .insert("TestPilot".to_string(), pilot_tpl);

    let pilot_id = game_logic
        .create_object("TestPilot", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("pilot");
    let tank_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("tank");
    assert!(!game_logic.host_object(tank_id).unwrap().is_unmanned());

    game_logic.queue_command(GameCommand {
        command_type: CommandType::Enter { target_id: tank_id },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![pilot_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    // Manned enemy vehicle: enter may fail (team/capacity) — recrew counter stays zero.
    assert_eq!(game_logic.usa_pilot_registry().recrews, 0);
    assert!(!game_logic.host_object(tank_id).unwrap().is_unmanned());
    assert_eq!(game_logic.host_object(tank_id).unwrap().team, Team::GLA);
}

#[test]
fn worker_shoes_completion_pays_authored_worker_supply_boost() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::game_logic::host_gla_worker::UPGRADE_GLA_WORKER_SHOES;
    // WorkerAIUpdate UpgradedSupplyBoost authored on the worker (retail 8).
    const AUTHORED_BOOST: u32 = 8;
    use crate::game_logic::host_upgrades::HostUpgradeKind;

    let mut game_logic = GameLogic::new();
    let mut player = Player::new(0, Team::GLA, "GLA", true);
    player.resources.supplies = 5000;
    game_logic.add_player(player);
    ensure_test_barracks_template(&mut game_logic);

    let mut worker_tpl = ThingTemplate::new("GLAInfantryWorker");
    worker_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Worker)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    worker_tpl.ai.worker_ai_update = true;
    worker_tpl.docking.supply_truck_metadata = Some(crate::game_logic::SupplyTruckMetadata {
        max_boxes: 3,
        warehouse_scan_distance: 100.0,
        warehouse_delay_frames: 0,
        center_delay_frames: 0,
        upgraded_supply_boost: AUTHORED_BOOST,
    });
    game_logic
        .definitions.templates
        .insert("GLAInfantryWorker".to_string(), worker_tpl);

    let mut supply_tpl = ThingTemplate::new("GLASupplyStash");
    supply_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::SupplyCenter)
        .add_kind_of(KindOf::Selectable)
        .set_health(1000.0);
    // Retail GLASupplyStash authors DockKind SUPPLY_CENTER; the dock
    // approach-queue fails closed (0 approach positions → claim refused)
    // without it, so drop-offs can never dock.
    supply_tpl.docking.dock_kind = crate::game_logic::DockKind::SupplyCenter;
    game_logic
        .definitions.templates
        .insert("GLASupplyStash".to_string(), supply_tpl);

    let barracks_id = game_logic
        .create_object("TestBarracks", Team::GLA, Vec3::new(-40.0, 0.0, 0.0))
        .expect("barracks");
    let worker_id = game_logic
        .create_object("GLAInfantryWorker", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("worker");
    let supply_id = game_logic
        .create_object("GLASupplyStash", Team::GLA, Vec3::new(5.0, 0.0, 0.0))
        .expect("supply");

    game_logic.queue_command(GameCommand {
        command_type: CommandType::QueueUpgrade {
            upgrade_name: UPGRADE_GLA_WORKER_SHOES.to_string(),
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![barracks_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    assert!(
        !game_logic
            .host_upgrades()
            .pending_of_kind(HostUpgradeKind::WorkerShoes)
            .is_empty()
    );

    // Retail Upgrade_GLAWorkerShoes BuildTime 10.0s (retail_build_time_secs)
    // now resolves onto the producer PRODUCTION_UPGRADE queue, so research
    // needs the full retail frames; the single-update residual assumed the
    // no-INI fallback. C++ ProductionUpdate owns the timer on the producer.
    for _ in 0..HostUpgradeKind::WorkerShoes.retail_research_frames() {
        game_logic.update_with_dt(LOGIC_FRAME_TIMESTEP);
    }

    assert!(
        !game_logic
            .host_upgrades()
            .completed_of_kind(HostUpgradeKind::WorkerShoes)
            .is_empty()
    );
    assert!(
        game_logic
            .get_player(0)
            .unwrap()
            .has_unlocked_upgrade(UPGRADE_GLA_WORKER_SHOES),
        "completion records the player's upgrade"
    );

    // Drop-off residual: worker with cargo deposits +8 shoes boost.
    {
        let ai_entry_frame = game_logic.timing.frame;
        let (w, fixture_partition_w) = game_logic
            .host_object_and_partition_mut(worker_id)
            .expect("worker mut");
        w.set_carried_supply_boxes(1);
        w.set_position_with_partition_owner(
            Vec3::new(5.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_w,
        );
        w.targeting.target = Some(supply_id);
        w.set_ai_state(
            AIState::ReturningResources,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let cash_before = game_logic
        .get_player(0)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);

    // The first update enters DockingCenter; the action runs on the next.
    game_logic.update_with_dt(1.0 / 30.0);
    game_logic.update_with_dt(1.0 / 30.0);

    let cash_after = game_logic
        .get_player(0)
        .map(|p| p.resources.supplies)
        .unwrap_or(0);
    let gained = cash_after.saturating_sub(cash_before);
    assert!(
        gained == 100 + AUTHORED_BOOST,
        "WorkerShoes drop-off must credit cargo + boost (gained={gained})"
    );
    let _ = barracks_id;
}

#[test]
fn late_trained_worker_inherits_player_shoes_speed() {
    use crate::game_logic::host_gla_worker::{
        UPGRADE_GLA_WORKER_SHOES, WORKER_BASE_SPEED, WORKER_SHOES_SPEED,
    };

    let mut game_logic = GameLogic::new();
    let mut player = Player::new(0, Team::GLA, "GLA", true);
    player.complete_researched_upgrade(
        UPGRADE_GLA_WORKER_SHOES,
        game_engine::common::system::upgrade::UpgradeType::Player,
    );
    game_logic.add_player(player);

    let mut other = Player::new(1, Team::GLA, "GLA2", false);
    game_logic.add_player(other);

    let mut worker_tpl = ThingTemplate::new("GLAInfantryWorker");
    worker_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Worker)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    game_logic
        .definitions.templates
        .insert("GLAInfantryWorker".to_string(), worker_tpl);

    let late_id = game_logic
        .create_object_for_player("GLAInfantryWorker", 0, Vec3::new(0.0, 0.0, 0.0))
        .expect("late worker");
    let late = game_logic.host_object(late_id).expect("late");
    assert!(
        late.has_upgrade_tag(UPGRADE_GLA_WORKER_SHOES),
        "PLAYER upgrade must stamp shoes on workers trained after research"
    );
    assert!(
        (late.movement.max_speed - WORKER_SHOES_SPEED).abs() < 0.01,
        "late worker must inherit WorkerShoes speed 30 (got {})",
        late.movement.max_speed
    );

    let other_id = game_logic
        .create_object_for_player("GLAInfantryWorker", 1, Vec3::new(10.0, 0.0, 0.0))
        .expect("other worker");
    let other_w = game_logic.host_object(other_id).expect("other");
    assert!(
        !other_w.has_upgrade_tag(UPGRADE_GLA_WORKER_SHOES),
        "same-faction player without shoes must not inherit"
    );
    assert!(
        (other_w.movement.max_speed - WORKER_BASE_SPEED).abs() < 0.01,
        "other player's late worker stays 25 (got {})",
        other_w.movement.max_speed
    );
}
