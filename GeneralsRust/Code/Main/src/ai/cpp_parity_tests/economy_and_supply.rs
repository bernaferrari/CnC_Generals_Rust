//! Supply center selection, collectors, and economic update parity tests.

use super::*;

#[test]
fn collector_returns_to_assigned_supply_center_over_nearer_center() {
    // `AIPlayer::queueSupplyTruck` sends `aiDock(center,
    // CMD_FROM_PLAYER)`.  SupplyTruckAIUpdate persists that center in
    // m_preferredDock, so the return leg must not switch to a different
    // closer depot in a normal multi-supply-center skirmish base.
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::USA,
        "USA AI",
        false,
    ));

    let mut supply_center = crate::game_logic::ThingTemplate::new("TestSupplyCenter");
    supply_center
        .add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::SupplyCenter);
    logic
        .definitions.templates
        .insert("TestSupplyCenter".into(), supply_center);

    let mut collector = crate::game_logic::ThingTemplate::new("TestCollector");
    collector
        .add_kind_of(crate::game_logic::KindOf::Vehicle)
        .add_kind_of(crate::game_logic::KindOf::Harvester);
    logic.definitions.templates.insert("TestCollector".into(), collector);

    let assigned_center = logic
        .create_object("TestSupplyCenter", Team::USA, Vec3::ZERO)
        .expect("assigned supply center");
    let nearer_center = logic
        .create_object("TestSupplyCenter", Team::USA, Vec3::new(125.0, 0.0, 0.0))
        .expect("nearer supply center");
    let collector_id = logic
        .create_object("TestCollector", Team::USA, Vec3::new(250.0, 0.0, 0.0))
        .expect("collector");
    let assigned_position = logic
        .host_object(assigned_center)
        .expect("assigned center live")
        .get_position();
    let frame = logic.timing.frame;
    {
        let collector = logic.host_object_mut(collector_id).expect("collector live");
        collector.work.supply.preferred_dock_id = Some(assigned_center);
        collector.set_carried_supply_boxes(1);
        collector.set_ai_state(
            crate::game_logic::AIState::ReturningResources,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    logic.update_with_dt(1.0 / LOGIC_FRAMES_PER_SECOND);

    let collector = logic
        .host_object(collector_id)
        .expect("collector after tick");
    let queued_destination = collector
        .movement
        .path
        .last()
        .copied()
        .or(collector.movement.target_position);
    assert_eq!(queued_destination, Some(assigned_position));
    assert_ne!(
        queued_destination,
        logic
            .host_object(nearer_center)
            .map(|center| center.get_position()),
        "a nearer center must not steal a collector assigned to another depot"
    );
}

#[test]
fn active_loose_collector_rejoins_one_supply_center_before_paid_replacement() {
    // Retail `AIPlayer::queueSupplyTruck` first scans active SupplyTruckAI
    // units with an unresolved `m_preferredDock`.  It assigns one to the
    // understaffed center and returns before `startTraining`, so losing a
    // supply center does not immediately buy a duplicate collector.
    let mut logic = crate::game_logic::GameLogic::new();
    logic.admit_object_ini_sources([(
        "SupplyReplacement.ini".into(),
        "Object AmericaSupplyCenter\n KindOf = STRUCTURE FS_SUPPLY_CENTER SELECTABLE\n BuildCost = 2000\n Body = ActiveBody BodyTag\n MaxHealth = 1000\n InitialHealth = 1000\n End\n Behavior = SpawnBehavior SpawnTag\n OneShot = Yes\n SpawnNumber = 1\n SpawnTemplateName = AmericaVehicleChinook\n End\n Behavior = SupplyCenterProductionExitUpdate ExitTag\n UnitCreatePoint = X:0 Y:0 Z:0\n NaturalRallyPoint = X:20 Y:0 Z:0\n End\nEnd\nObject AmericaVehicleChinook\n KindOf = VEHICLE AIRCRAFT HARVESTER SELECTABLE\n BuildCost = 1200\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = SupplyTruckAIUpdate TruckAI\n End\nEnd\nObject TestSupplySource\n KindOf = SUPPLY_SOURCE\nEnd\n".into(),
    )]).expect("authored supply fixture");
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 5_000;
    logic.add_player(player);

    // Costs, KindOf and the SUPPLY_SOURCE are all authored above: an
    // admitted ThingFactory ignores post-admission template edits.

    // `ObjectID` validity in C++ is an existence test, not merely an
    // alive-state test.  The active survivor must therefore carry an ID
    // that is absent from the host object store (equivalent to a center
    // that already completed its destruction lifecycle).
    let missing_former_dock = ObjectId(100_000);
    assert!(logic.host_object(missing_former_dock).is_none());

    let replacement_center = logic
        .create_object("AmericaSupplyCenter", Team::USA, Vec3::new(100.0, 0.0, 0.0))
        .expect("replacement center");
    for _ in 0..32 {
        logic.timing.frame += 1;
        logic.update_spawn_behavior_with_effects(&mut Default::default()).unwrap();
    }
    // Remove its authored starter so this test isolates the survivor from
    // the destroyed center.  The parent one-shot latch stays fired, as it
    // would in a real match after that starter had been lost in combat.
    let starter_ids: Vec<ObjectId> = logic
        .host_objects()
        .registered()
        .filter_map(|(&id, object)| {
            (object.work.producer_id == Some(replacement_center)
                && object
                    .identity.template_name
                    .eq_ignore_ascii_case("AmericaVehicleChinook"))
            .then_some(id)
        })
        .collect();
    assert_eq!(starter_ids.len(), 1, "authored one-shot starter exists");
    for starter_id in starter_ids {
        logic.destroy_object(starter_id).unwrap();
    }
    logic.process_destroy_list();
    assert!(
        logic
            .host_object(replacement_center)
            .is_some_and(|center| center.life.spawn_behavior.schedule.initial_times_inited
                && !center.life.spawn_behavior.schedule.active
                && center.life.spawn_behavior.schedule.oneshot_remaining == 0)
    );

    let source_id = logic
        .create_object(
            "TestSupplySource",
            Team::Neutral,
            Vec3::new(132.0, 0.0, 0.0),
        )
        .expect("nearby supply source");
    logic
        .host_object_mut(source_id)
        .expect("source live")
        .set_warehouse_boxes(200);

    let loose_collector = logic
        .create_object(
            "AmericaVehicleChinook",
            Team::USA,
            Vec3::new(140.0, 0.0, 0.0),
        )
        .expect("surviving collector");
    let frame = logic.timing.frame;
    {
        let (collector, attack_events) = logic
            .host_object_and_attack_events_mut(loose_collector)
            .expect("surviving collector live");
        collector.work.supply.preferred_dock_id = Some(missing_former_dock);
        collector.set_order_target(
            Some(source_id),
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        collector.set_ai_state(
            crate::game_logic::AIState::Gathering,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    let cash_before = logic.get_player(1).expect("AI player").effective_supplies();
    let mut ai = ai_for_world(&logic, 1, Team::USA, AIDifficulty::Medium);
    ai.process_team_queue(&mut logic, 0.0);

    let collector = logic
        .host_object(loose_collector)
        .expect("reassigned collector live");
    assert_eq!(collector.work.supply.preferred_dock_id, Some(replacement_center));
    assert_eq!(collector.ai_state(), crate::game_logic::AIState::Gathering);
    assert_eq!(collector.targeting.target, Some(source_id));
    assert!(
        ai.team_queue.is_empty(),
        "C++ returns after one active-collector reassignment before creating a paid work order"
    );
    assert_eq!(
        logic
            .host_object(replacement_center)
            .and_then(|center| center.work.building_data.as_ref())
            .map(|building| building.production_queue.len()),
        Some(0),
        "the factory does not receive a paid replacement in the reassignment pass"
    );
    assert_eq!(
        logic
            .get_player(1)
            .expect("AI player after reassignment")
            .effective_supplies(),
        cash_before,
        "reassigning an existing collector is free"
    );
}

#[test]
fn economic_update_does_not_invent_random_supply_or_power_pads() {
    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "USA AI", false);
    player.resources.supplies = 10;
    player.power_available = -40;
    logic.add_player(player);
    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.add_building("AmericaBarracks", Vec3::ZERO, 1);
    let before = ai.building_queue.len();
    ai.next_building_time = 0.0;
    logic.behavior.ai_manager.ai_players.insert(1, ai);
    logic.timing.frame = 1;
    let data = AiDataView::from_world(&logic);
    logic.update_owned_ai_economy(1, 0.0, &data).unwrap();
    let ai = &logic.behavior.ai_manager.ai_players[&1];
    assert_eq!(
        ai.building_queue.len(),
        before,
        "low cash / brown-out must not append invented SupplyCenter/PowerPlant pads"
    );
    assert!(
        !ai.building_queue
            .iter()
            .any(|b| b.template_name.contains("SupplyCenter")
                || b.template_name.contains("PowerPlant")),
        "no extra supply/power pads outside the authored list"
    );
}

fn insert_warehouse_template(logic: &mut crate::game_logic::GameLogic, name: &str) {
    let mut pile = crate::game_logic::ThingTemplate::new(name);
    pile.add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::SupplySource);
    pile.docking.dock_kind = crate::game_logic::DockKind::SupplyWarehouse;
    logic.definitions.templates.insert(name.into(), pile);
}

#[test]
fn find_supply_center_without_acquired_enemy_does_not_use_human_as_enemy() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(1, Team::USA, "AI", false));
    logic.add_player(crate::game_logic::Player::new(2, Team::China, "Human", true));
    logic.select_local_player(Some(2));
    insert_warehouse_template(&mut logic, "SupplyWarehouse");
    let mut building = crate::game_logic::ThingTemplate::new("HumanBuilding");
    building.add_kind_of(crate::game_logic::KindOf::Structure);
    logic.definitions.templates.insert("HumanBuilding".into(), building);
    logic.create_object_for_player("HumanBuilding", 2, Vec3::new(100.0, 0.0, 0.0)).unwrap();
    let warehouse = logic
        .create_object("SupplyWarehouse", Team::Neutral, Vec3::new(90.0, 0.0, 0.0))
        .unwrap();
    logic.host_object_mut(warehouse).unwrap().set_warehouse_boxes(50);

    let ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    assert_eq!(ai.find_supply_center(&logic, 100), Some(warehouse));
}

#[test]
fn find_supply_center_uses_origin_for_enemy_without_structures() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    logic.add_player(crate::game_logic::Player::new(1, Team::USA, "AI", false));
    logic.add_player(crate::game_logic::Player::new(2, Team::China, "Enemy", true));
    insert_warehouse_template(&mut logic, "SupplyWarehouse");
    let warehouse = logic
        .create_object("SupplyWarehouse", Team::Neutral, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    logic.host_object_mut(warehouse).unwrap().set_warehouse_boxes(50);

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.base_center = Vec3::new(100.0, 0.0, 0.0);
    ai.enemy_player_id = Some(2);
    assert_eq!(ai.find_supply_center(&logic, 100), None);
}

#[test]
fn find_supply_center_uses_warehouse_dock_and_cash_gen_and_sixty_forty() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    logic.add_player(crate::game_logic::Player::new(
        1,
        Team::USA,
        "USA AI",
        false,
    ));
    logic.add_player(crate::game_logic::Player::new(
        2,
        Team::China,
        "China",
        true,
    ));
    insert_warehouse_template(&mut logic, "SupplyWarehouse");
    let mut sc = crate::game_logic::ThingTemplate::new("AmericaSupplyCenter");
    sc.add_kind_of(crate::game_logic::KindOf::Structure)
        .add_kind_of(crate::game_logic::KindOf::SupplyCenter);
    logic.definitions.templates.insert("AmericaSupplyCenter".into(), sc);

    let bare = {
        let mut t = crate::game_logic::ThingTemplate::new("BarePile");
        t.add_kind_of(crate::game_logic::KindOf::SupplySource)
            .add_kind_of(crate::game_logic::KindOf::Harvestable);
        t
    };
    logic.definitions.templates.insert("BarePile".into(), bare);
    let bare_id = logic
        .create_object("BarePile", Team::Neutral, Vec3::new(10.0, 0.0, 0.0))
        .expect("bare");
    if let Some(obj) = logic.host_object_mut(bare_id) {
        obj.work.stored_resources.supplies = 9_000;
    }

    let mut ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    ai.base_center = Vec3::ZERO;
    ai.enemy_player_id = Some(2);
    assert!(
        ai.find_supply_center(&logic, 100).is_none(),
        "no SupplyWarehouseDockUpdate → skip"
    );

    let near = logic
        .create_object("SupplyWarehouse", Team::Neutral, Vec3::new(80.0, 0.0, 0.0))
        .expect("near");
    if let Some(obj) = logic.host_object_mut(near) {
        obj.set_warehouse_boxes(50);
    }
    let far = logic
        .create_object("SupplyWarehouse", Team::Neutral, Vec3::new(400.0, 0.0, 0.0))
        .expect("far");
    if let Some(obj) = logic.host_object_mut(far) {
        obj.set_warehouse_boxes(50);
    }
    assert_eq!(ai.find_supply_center(&logic, 100), Some(near));

    let own = logic
        .create_object("AmericaSupplyCenter", Team::USA, Vec3::new(80.0, 0.0, 0.0))
        .expect("own SC");
    if let Some(obj) = logic.host_object_mut(own) {
        obj.owner_player_id = Some(1);
    }
    assert_eq!(
        ai.find_supply_center(&logic, 100),
        Some(far),
        "own cash-gen within CLOSE_DIST skips the near warehouse"
    );

    logic.destroy_object(own).unwrap();
    logic.destroy_object(near).unwrap();
    // Warehouse at 100 is closer to the China structure midpoint (0) than
    // to our base at 1000 under the 60/40 expansion gate.
    logic.set_fixture_object_position(far, Vec3::new(100.0, 0.0, 0.0));
    let enemy_cc = {
        let mut t = crate::game_logic::ThingTemplate::new("ChinaCommandCenter");
        t.add_kind_of(crate::game_logic::KindOf::Structure)
            .add_kind_of(crate::game_logic::KindOf::CommandCenter);
        t
    };
    logic
        .definitions.templates
        .insert("ChinaCommandCenter".into(), enemy_cc);
    let _ = logic
        .create_object("ChinaCommandCenter", Team::China, Vec3::ZERO)
        .expect("enemy CC");
    ai.base_center = Vec3::new(1000.0, 0.0, 0.0);
    assert!(
        ai.find_supply_center(&logic, 100).is_none(),
        "60/40 closer to enemy structure bounds than to us"
    );
}

#[test]
fn find_supply_center_halves_cash_floor_then_stops_at_one_hundred() {
    let mut logic = crate::game_logic::GameLogic::new();
    logic.admit_production_energy_base(
        game_engine::common::ini::ini_game_data::ProductionEnergyRules {
            value_per_supply_box: 75,
            ..Default::default()
        },
    );
    insert_warehouse_template(&mut logic, "SupplyWarehouse");
    let id = logic
        .create_object("SupplyWarehouse", Team::Neutral, Vec3::new(50.0, 0.0, 0.0))
        .expect("wh");
    if let Some(obj) = logic.host_object_mut(id) {
        obj.set_warehouse_boxes(2);
    }
    let ai = AIPlayer::new(1, Team::USA, AIDifficulty::Medium);
    assert!(
        ai.find_supply_center(&logic, 200).is_none(),
        "C++ do/while: fail at 200, halve to 100, stop without another pass"
    );
    assert_eq!(ai.find_supply_center(&logic, 140), Some(id));
}
