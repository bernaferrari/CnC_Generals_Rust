use super::*;

#[test]
fn authored_supply_spawn_requires_exit_and_is_isolated_between_same_id_worlds() {
    fn world(exit: bool) -> (GameLogic, ObjectId) {
        let mut logic = GameLogic::new();
        admit_supply_spawn_fixture(&mut logic, "SupplyProbe", "SupplyProbeCollector", exit);
        logic.add_player(Player::new(0, Team::USA, "USA", true));
        let center = logic.create_object_for_player("SupplyProbe", 0, Vec3::ZERO).unwrap();
        (logic, center)
    }
    let (mut missing, missing_center) = world(false);
    let (mut peer, peer_center) = world(true);
    assert_eq!(missing_center, peer_center);
    advance_supply_spawns(&mut missing);
    assert!(!missing.host_objects().registered_values().any(|unit| unit.work.producer_id == Some(missing_center)));
    assert!(!peer.host_objects().registered_values().any(|unit| unit.work.producer_id == Some(peer_center)));
    advance_supply_spawns(&mut peer);
    assert_eq!(peer.host_objects().registered_values().filter(|unit| unit.work.producer_id == Some(peer_center)).count(), 1);
    assert_eq!(peer.get_player(0).unwrap().statistics.units_built(), 1);
    assert_eq!(missing.get_player(0).unwrap().statistics.units_built(), 0);
    let collector = peer.host_objects().registered_values()
        .find(|unit| unit.work.producer_id == Some(peer_center)).unwrap();
    assert!(collector.work.supply.force_pending, "exit forces wanting even before a warehouse is available");
    assert_eq!(collector.work.supply.truck_state, crate::game_logic::SupplyTruckState::Wanting);
    advance_supply_spawns(&mut missing);
    assert!(!missing.host_objects().registered_values().any(|unit| unit.work.producer_id == Some(missing_center)));
    assert_eq!(peer.host_objects().registered_values().filter(|unit| unit.work.producer_id == Some(peer_center)).count(), 1);
}

#[test]
fn authored_supply_spawn_save_continuation_does_not_create_a_second_collector() {
    fn world() -> GameLogic {
        let mut logic = GameLogic::new();
        admit_supply_spawn_fixture(&mut logic, "SavedSupply", "SavedCollector", true);
        logic.add_player(Player::new(0, Team::USA, "USA", true));
        logic
    }
    let mut logic = world();
    let center = logic.create_object_for_player("SavedSupply", 0, Vec3::ZERO).unwrap();
    advance_supply_spawns(&mut logic);
    let child = logic.host_objects().registered_values()
        .find(|object| object.work.producer_id == Some(center)).unwrap().id;
    let directory = tempfile::TempDir::new().unwrap();
    let mut saves = crate::save_load::SaveFileManager::with_save_directory(directory.path());
    saves.init().unwrap();
    let info = crate::save_load::SaveGameInfo {
        pristine_map_name: None,
        filename: "supply_spawn".into(),
        display_name: "supply_spawn".into(),
        description: String::new(),
        map_name: "SupplySpawnMap".into(),
        campaign_side: None,
        mission_number: None,
        save_date: std::time::SystemTime::now(),
        game_version: env!("CARGO_PKG_VERSION").into(),
        play_time: std::time::Duration::ZERO,
        difficulty: crate::save_load::GameDifficulty::Medium,
        save_type: crate::save_load::SaveFileType::Normal,
    };
    saves.save_game("supply_spawn", &logic, &info).unwrap();
    let mut loaded = world();
    saves.load_game("supply_spawn", &mut loaded).unwrap();
    advance_supply_spawns(&mut loaded);
    let children: Vec<_> = loaded.host_objects().registered_values()
        .filter(|object| object.work.producer_id == Some(center)).map(|object| object.id).collect();
    assert_eq!(children, vec![child]);
}

#[test]
fn supply_center_one_shot_collector_enters_authored_wanting_route_without_passive_income() {

    let mut logic = GameLogic::new();
    admit_supply_spawn_fixture_with(
        &mut logic,
        "AmericaSupplyCenter",
        "AmericaVehicleChinook",
        "Behavior = SupplyCenterProductionExitUpdate ExitTag\n UnitCreatePoint = X:0 Y:0 Z:0\n NaturalRallyPoint = X:20 Y:0 Z:0\n End\n",
        FINITE_WAREHOUSE,
    );
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 500;
    logic.add_player(player);

    let source = logic
        .create_object("FiniteWarehouse", Team::Neutral, Vec3::new(80.0, 0.0, 0.0))
        .expect("finite supply source");

    let cash_before = logic.get_player(0).expect("player").resources.supplies;
    let center_id = logic
        .create_object_for_player("AmericaSupplyCenter", 0, Vec3::ZERO)
        .expect("supply center");
    advance_supply_spawns(&mut logic);
    let collector_id = logic
        .host_objects()
        .registered_values()
        .find(|object| object.work.producer_id == Some(center_id))
        .map(|object| object.id)
        .expect("one-shot collector");
    let collector = logic.host_object(collector_id).expect("collector");
    assert_eq!(collector.targeting.target, Some(source));
    assert_eq!(collector.work.supply.preferred_dock_id, Some(center_id));
    assert_eq!(collector.ai_state(), AIState::Gathering);

    // A frame with a still-empty collector is not an economy event.  The
    // only credit path is ReturningResources at the exact owned center.
    logic.update();
    assert_eq!(
        logic.get_player(0).expect("player").resources.supplies,
        cash_before,
        "no fabricated base or supply-center income",
    );
    assert!(logic.take_supply_dropoff_events().is_empty());
}
#[test]
fn supply_center_one_shot_collector_uses_exit_interface() {

    let mut logic = GameLogic::new();
    // GrantTemporaryStealth is an INI duration: 20000 ms = 600 logic frames.
    // C++ receiveGrant needs the worker's own authored StealthUpdate.
    admit_supply_spawn_fixture_full(
        &mut logic,
        "GLASupplyStash",
        "GLAInfantryWorker",
        "Behavior = SupplyCenterProductionExitUpdate ExitTag\n UnitCreatePoint = X:12 Y:-8 Z:0\n NaturalRallyPoint = X:24 Y:0 Z:0\n GrantTemporaryStealth = 20000\n End\n",
        FINITE_WAREHOUSE,
        "Behavior = StealthUpdate StealthTag\n StealthDelay = 2000\n InnateStealth = No\n End\n",
    );
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));

    let _source = logic
        .create_object("FiniteWarehouse", Team::Neutral, Vec3::new(80.0, 0.0, 0.0))
        .expect("finite supply source");

    let unit_create = [12.0, -8.0, 0.0];
    let natural = [24.0, 0.0, 0.0];

    let center_pos = Vec3::new(50.0, 0.0, 50.0);
    let center_id = logic
        .create_object_for_player("GLASupplyStash", 0, center_pos)
        .expect("stash");
    advance_supply_spawns(&mut logic);
    let first_id = logic
        .host_objects()
        .registered_values()
        .find(|object| object.work.producer_id == Some(center_id))
        .map(|object| object.id)
        .expect("one-shot collector");

    let (producer_pos, forward) = {
        let center = logic.host_object(center_id).expect("center");
        (center.get_position(), center.thing().get_direction_vector())
    };
    let expected_door =
        crate::game_logic::host_production_buildable_command_residual::transform_model_exit_offset(
            producer_pos,
            forward,
            (unit_create[0], unit_create[1], unit_create[2]),
        );
    let expected_natural =
        crate::game_logic::host_production_buildable_command_residual::transform_model_exit_offset(
            producer_pos,
            forward,
            (natural[0], natural[1], natural[2]),
        );
    let exit = logic
        .host_object(center_id)
        .expect("center meta")
        .thing()
        .template
        .construction.production_exit_metadata
        .expect("supply exit");
    let offset_point = exit.natural_rally_point_with_path_offset(
        generals_sim::pathfinding::PATHFIND_CELL_SIZE_F,
    );
    let offset_natural =
        crate::game_logic::host_production_buildable_command_residual::transform_model_exit_offset(
            producer_pos,
            forward,
            (offset_point[0], offset_point[1], offset_point[2]),
        );

    let first = logic.host_object(first_id).expect("first collector");
    let first_pos = first.get_position();
    assert!(
        ((first_pos.x - expected_door.x).powi(2) + (first_pos.z - expected_door.z).powi(2)).sqrt()
            < 0.5,
        "one-shot must exit at UnitCreatePoint, pos={first_pos:?} door={expected_door:?} origin={center_pos:?}"
    );
    assert!(
        ((first_pos.x - center_pos.x).powi(2) + (first_pos.z - center_pos.z).powi(2)).sqrt() > 4.0,
        "one-shot must not spawn at building origin"
    );
    let path = first.movement.path.clone();
    assert!(
        path.iter().any(|wp| wp.distance(expected_natural) < 1.0)
            || first
                .movement
                .target_position
                .is_some_and(|dest| dest.distance(expected_natural) < 1.0),
        "supply ExitInterface walks raw natural rally, path={path:?} natural={expected_natural:?}"
    );
    assert!(
        path.iter().all(|wp| wp.distance(offset_natural) > 5.0)
            && first
                .movement
                .target_position
                .is_none_or(|dest| dest.distance(offset_natural) > 5.0),
        "C++ supply exit does not add the 2-cell path offset, path={path:?} offset={offset_natural:?}"
    );

    let second_center = logic
        .create_object_for_player("GLASupplyStash", 0, Vec3::new(250.0, 0.0, 50.0))
        .expect("second stash");
    let custom_rally = Vec3::new(200.0, 0.0, 80.0);
    if let Some(center) = logic.host_object_mut(second_center) {
        center.status.stealthed = true;
        if let Some(building) = center.work.building_data.as_mut() {
            building.rally_point = Some(custom_rally);
        }
    }
    advance_supply_spawns(&mut logic);
    let second_id = logic.host_objects().registered_values()
        .find(|object| object.work.producer_id == Some(second_center))
        .map(|object| object.id).expect("stealthed one-shot");
    let second = logic.host_object(second_id).expect("second collector");
    assert!(
        second.status.stealthed,
        "stealthed GLA stash must GrantTemporaryStealth on the starter worker"
    );
    assert!(
        second.sensors.stealth_update.frames_granted > 0 && second.sensors.stealth_update.frames_granted <= 600,
        "retail GrantTemporaryStealth 20000ms starts at 600 frames, got {}",
        second.sensors.stealth_update.frames_granted
    );
    assert!(
        second
            .movement
            .path
            .iter()
            .any(|wp| wp.distance(custom_rally) < 1.0)
            || second
                .movement
                .target_position
                .is_some_and(|dest| dest.distance(custom_rally) < 1.0),
        "supply ExitInterface walks custom rally after natural, path={:?}",
        second.movement.path
    );
}

#[test]
fn supply_dock_command_paths_to_the_chosen_warehouse() {
    use crate::game_logic::{DockKind, SupplyTruckMetadata, SupplyTruckState};
    let mut logic = GameLogic::new();
    let mut truck = ThingTemplate::new("AmericaSupplyTruck");
    truck
        .add_kind_of(KindOf::Harvester)
        .add_kind_of(KindOf::Vehicle)
        .set_health(100.0);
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
    logic.definitions.templates.insert(warehouse.name.clone(), warehouse);
    let source = logic
        .create_object("FiniteWarehouse", Team::Neutral, Vec3::new(80.0, 0.0, 0.0))
        .expect("warehouse");
    let id = logic
        .create_object("AmericaSupplyTruck", Team::USA, Vec3::ZERO)
        .expect("truck");
    assert!(logic.unit_command_dock_at_supply_warehouse(id, source));
    let truck = logic.host_object(id).expect("truck");
    assert_eq!(truck.work.supply.truck_state, SupplyTruckState::Wanting);
    assert!(truck.work.supply.force_pending);
    assert_eq!(truck.work.supply.preferred_dock_id, Some(source));
    assert_eq!(truck.ai_state(), AIState::Gathering);
    assert!(
        truck.motion.navigation.waiting_for_path || !truck.movement.path.is_empty(),
        "gather must request a path, path={:?}",
        truck.movement.path
    );
}

#[test]
fn supply_truck_gather_credits_retail_value_per_box() {
    use crate::game_logic::{DockKind, SupplyTruckMetadata, SupplyTruckState};

    let mut logic = GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 0;
    logic.add_player(player);

    let mut truck = ThingTemplate::new("AmericaVehicleChinook");
    truck.add_kind_of(KindOf::Harvester).set_health(100.0);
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
        .create_object("FiniteWarehouse", Team::Neutral, Vec3::new(2.0, 0.0, 0.0))
        .expect("warehouse");
    {
        let warehouse = logic.host_object_mut(source).expect("warehouse mut");
        warehouse.set_warehouse_boxes(10);
    }

    let collector_id = logic
        .create_object_for_player("AmericaVehicleChinook", 0, Vec3::ZERO)
        .expect("collector");
    {
        let (collector, attack_events) = logic
            .host_object_and_attack_events_mut(collector_id)
            .expect("collector mut");
        collector.set_target(
            Some(source),
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        collector.set_ai_state(
            AIState::Gathering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        collector.work.supply.truck_state = SupplyTruckState::DockingWarehouse;
        collector.work.supply.next_dock_action_frame = 0;
        collector.set_carried_supply_boxes(0);
    }

    let _ = logic.update_support_states(&[collector_id, source], 1.0 / 30.0);

    let cargo = logic
        .host_object(collector_id)
        .expect("collector after").carried_supply_boxes();
    assert_eq!(
        cargo,
        1,
        "one warehouse action transfers one physical box"
    );
    let warehouse = logic.host_object(source).expect("warehouse after");
    assert_eq!(warehouse.work.supply.drawable_max_boxes, 10);
    assert_eq!(
        warehouse.work.supply.drawable_boxes, 9,
        "C++ updateDrawableSupplyStatus must drop one crate visual"
    );
    let collector = logic.host_object(collector_id).expect("collector crates");
    assert_eq!(collector.work.supply.drawable_max_boxes, 4);
    assert_eq!(
        collector.work.supply.drawable_boxes, 1,
        "C++ gainOneBox must update collector crate count"
    );
    assert!(
        crate::game_logic::host_supply_gather::collector_carrying_from_boxes(
            collector.work.supply.drawable_boxes
        ),
        "loaded collector must be CARRYING"
    );
}

#[test]
fn adjacent_supply_dock_takes_a_box() {
    use crate::game_logic::{DockKind, SupplyTruckMetadata};
    let mut logic = GameLogic::new();
    let mut truck = ThingTemplate::new("AmericaSupplyTruck");
    truck
        .add_kind_of(KindOf::Harvester)
        .add_kind_of(KindOf::Vehicle)
        .set_health(100.0);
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
    logic.definitions.templates.insert(warehouse.name.clone(), warehouse);
    let at = Vec3::new(40.0, 0.0, 40.0);
    let source = logic
        .create_object("FiniteWarehouse", Team::Neutral, at)
        .expect("warehouse");
    let id = logic
        .create_object("AmericaSupplyTruck", Team::USA, at)
        .expect("truck");
    if let Some(warehouse) = logic.host_object_mut(source) {
        warehouse.set_warehouse_boxes(10);
    }
    assert!(logic.unit_command_dock_at_supply_warehouse(id, source));
    let _ = logic.update_support_states(&[id, source], 1.0 / 30.0);
    let _ = logic.update_support_states(&[id, source], 1.0 / 30.0);
    let truck = logic.host_object(id).expect("truck");
    let carried = truck.carried_supply_boxes();
    assert!(
        carried > 0,
        "a truck on the warehouse must take a box, carried={carried} ai={:?} state={:?}",
        truck.ai_state(),
        truck.work.supply.truck_state
    );
}

#[test]
fn full_truck_returns_to_its_supply_center() {
    use crate::game_logic::{DockKind, Player, SupplyTruckMetadata};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut truck = ThingTemplate::new("AmericaSupplyTruck");
    truck
        .add_kind_of(KindOf::Harvester)
        .add_kind_of(KindOf::Vehicle)
        .set_health(100.0);
    truck.docking.supply_truck_metadata = Some(SupplyTruckMetadata {
        max_boxes: 1,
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
    logic.definitions.templates.insert(warehouse.name.clone(), warehouse);
    let mut center = ThingTemplate::new("AmericaSupplyCenter");
    center
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::SupplyCenter)
        .set_health(1000.0);
    center.docking.dock_kind = DockKind::SupplyCenter;
    logic.definitions.templates.insert(center.name.clone(), center);
    let pad = Vec3::new(20.0, 0.0, 20.0);
    let source = logic
        .create_object("FiniteWarehouse", Team::Neutral, pad)
        .expect("warehouse");
    if let Some(warehouse) = logic.host_object_mut(source) {
        warehouse.set_warehouse_boxes(10);
    }
    let center_id = logic
        .create_object_for_player("AmericaSupplyCenter", 0, Vec3::new(80.0, 0.0, 20.0))
        .expect("center");
    if let Some(center) = logic.host_object_mut(center_id) {
        center.work.construction.percent = 1.0;
        center.set_status_under_construction(false);
    }
    let id = logic
        .create_object_for_player("AmericaSupplyTruck", 0, pad)
        .expect("truck");
    if let Some(truck) = logic.host_object_mut(id) {
        truck.set_carried_supply_boxes(1);
    }
    assert!(logic.unit_command_dock_at_supply_warehouse(id, source));
    let _ = logic.update_support_states(&[id, source, center_id], 1.0 / 30.0);
    let _ = logic.update_support_states(&[id, source, center_id], 1.0 / 30.0);
    let truck = logic.host_object(id).expect("truck");
    assert_eq!(
        truck.ai_state(),
        AIState::ReturningResources,
        "a full truck must head for its supply center, state={:?}",
        truck.work.supply.truck_state
    );

    if let Some(truck) = logic.host_object_mut(id) {
        truck.movement.clear_path();
        truck.motion.navigation.waiting_for_path = false;
    }
    let _ = logic.update_support_states(&[id, source, center_id], 1.0 / 30.0);
    {
        let truck = logic.host_object(id).expect("repath");
        assert!(
            truck.motion.navigation.waiting_for_path || !truck.movement.path.is_empty(),
            "a lost return route must be requested again"
        );
    }

    if let Some((truck, fixture_partition_truck)) = logic.host_object_and_partition_mut(id) {
        truck.set_position_with_partition_owner(
            Vec3::new(80.0, 0.0, 20.0),
            0,
            &mut Default::default(),
            fixture_partition_truck,
        );
    }
    let starting = logic.get_player(0).expect("player").resources.supplies;
    let _ = logic.update_support_states(&[id, source, center_id], 1.0 / 30.0);
    let _ = logic.update_support_states(&[id, source, center_id], 1.0 / 30.0);
    let truck = logic.host_object(id).expect("after deposit");
    assert_eq!(truck.carried_supply_boxes(), 0);
    assert_eq!(
        logic.get_player(0).expect("player").resources.supplies,
        starting + 100,
        "the supply center must credit the carried box"
    );
}

#[test]
fn warehouse_set_value_updates_live_host_stock() {
    use crate::game_logic::DockKind;
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::Neutral, "N", false));
    let mut warehouse = ThingTemplate::new("SupplyWarehouse");
    warehouse
        .add_kind_of(KindOf::SupplySource)
        .set_health(1000.0);
    warehouse.docking.dock_kind = DockKind::SupplyWarehouse;
    warehouse.docking.dock_starting_boxes = Some(400);
    logic.definitions.templates.insert(warehouse.name.clone(), warehouse);
    let id = logic
        .create_object("SupplyWarehouse", Team::Neutral, Vec3::ZERO)
        .expect("warehouse");
    logic
        .host_object_mut(id)
        .expect("wh")
        .set_warehouse_boxes(400);
    {
        let obj = logic.host_object_mut(id).expect("name");
        obj.identity.name = "MapWarehouse".into();
    }
    logic.initialize_receiving_named_cache_for_fixture();
    logic
        .scenario.scripting.mission_scripts
        .queue_warehouse_set_value("MapWarehouse", 1000);
    logic.update_supply_warehouse_crippling().unwrap();
    let obj = logic.host_object(id).expect("after set");
    assert_eq!(obj.warehouse_boxes(), 10);
    assert_eq!(obj.work.supply.drawable_boxes, 10);
}

#[test]
fn warehouses_keep_script_values_and_heal_clocks_per_world() {
    use crate::game_logic::DockKind;
    use generals_sim::resource_gathering::WarehouseCripplingState;

    fn world() -> (GameLogic, ObjectId) {
        let mut logic = GameLogic::new();
        let mut warehouse = ThingTemplate::new("SupplyWarehouse");
        warehouse
            .add_kind_of(KindOf::SupplySource)
            .set_health(1000.0);
        warehouse.docking.dock_kind = DockKind::SupplyWarehouse;
        logic.definitions.templates.insert(warehouse.name.clone(), warehouse);
        let id = logic
            .create_object("SupplyWarehouse", Team::Neutral, Vec3::ZERO)
            .expect("warehouse");
        logic.host_object_mut(id).unwrap().identity.name = "MapWarehouse".into();
        logic.initialize_receiving_named_cache_for_fixture();
        (logic, id)
    }

    let (mut first, first_id) = world();
    let (mut second, second_id) = world();
    assert_eq!(first_id, second_id, "independent worlds reuse ObjectId");
    first.queue_warehouse_set_value_request("MapWarehouse", 1000);
    second.queue_warehouse_set_value_request("MapWarehouse", 3000);
    first.queue_warehouse_set_value_request("MapWarehouse", 2000);

    second.update_supply_warehouse_crippling().unwrap();
    first.update_supply_warehouse_crippling().unwrap();
    assert_eq!(
        first
            .host_object(first_id)
            .unwrap()
            .warehouse_boxes(),
        20,
        "the last value in this world's FIFO queue wins"
    );
    assert_eq!(
        second
            .host_object(second_id)
            .unwrap()
            .warehouse_boxes(),
        30
    );

    first.restore_warehouse_crippling_states(vec![(
        first_id,
        WarehouseCripplingState::new(700.0, 101, 111),
    )]);
    second.restore_warehouse_crippling_states(vec![(
        second_id,
        WarehouseCripplingState::new(300.0, 202, 222),
    )]);
    let first_clock = first.snapshot_warehouse_crippling_states()[0].1;
    let second_clock = second.snapshot_warehouse_crippling_states()[0].1;
    assert_ne!(first_clock, second_clock);
    first.queue_warehouse_set_value_request("MapWarehouse", 3000);
    let replacement = first.host_object(first_id).unwrap().clone();
    assert!(first.try_add_object(replacement.clone()).is_err());
    assert_eq!(
        first.snapshot_warehouse_crippling_states()[0].1,
        first_clock
    );
    first.destroy_object(first_id).unwrap();
    first.process_destroy_list();
    first.add_object(replacement);
    assert!(
        first.snapshot_warehouse_crippling_states().is_empty(),
        "fresh same-ID admission must not inherit the old object's heal clocks"
    );
    first.reset();
    assert!(first.snapshot_warehouse_crippling_states().is_empty());
    assert!(first.drain_warehouse_set_value_requests().is_empty());
    assert_eq!(
        second.snapshot_warehouse_crippling_states()[0].1,
        second_clock
    );
    second.destroy_object(second_id).unwrap();
    second.update_supply_warehouse_crippling().unwrap();
    assert!(
        second.snapshot_warehouse_crippling_states().is_empty(),
        "destroyed warehouse clocks are pruned from that world"
    );
}

#[test]
fn crippled_warehouse_releases_an_approaching_collector_and_kills_one_inside() {
    use crate::game_logic::{SupplyTruckState, host_usa_pilot::HostDeathType};
    use crate::game_logic::combat::DamageType;
    use crate::game_logic::object::DamageHitContext;

    fn world(inside: bool) -> (GameLogic, ObjectId, ObjectId) {
        let mut world = GameLogic::new();
        admit_supply_spawn_fixture_with(
            &mut world,
            "CrippleProbeCenter",
            "CrippleProbeCollector",
            "",
            FINITE_WAREHOUSE,
        );
        world.add_player(Player::new(0, Team::USA, "USA", true));
        let warehouse = world.create_object("FiniteWarehouse", Team::Neutral, Vec3::ZERO).unwrap();
        let collector = world
            .create_object_for_player("CrippleProbeCollector", 0, Vec3::ZERO)
            .unwrap();
        {
            let unit = world.host_object_mut(collector).unwrap();
            unit.targeting.target = Some(warehouse);
            unit.set_ai_state(AIState::Gathering, 0, &mut ObjectAudio::record(&mut Vec::new()));
        }
        if inside {
            let _ = world.update_support_states(&[collector], 1.0 / 30.0);
            assert_eq!(
                world.host_object(collector).unwrap().work.supply.truck_state,
                SupplyTruckState::DockingWarehouse,
            );
        } else {
            assert!(world.try_claim_dock_for_test(warehouse, collector).unwrap());
            assert_ne!(
                world.host_object(collector).unwrap().work.supply.truck_state,
                SupplyTruckState::DockingWarehouse,
            );
        }
        assert_eq!(world.host_object(warehouse).unwrap().work.docking.active_docker, Some(collector));
        (world, warehouse, collector)
    }

    let (mut inside, warehouse, collector) = world(true);
    let (mut approaching, peer_warehouse, peer_collector) = world(false);
    assert_eq!((warehouse, collector), (peer_warehouse, peer_collector));
    for world in [&mut inside, &mut approaching] {
        world.apply_owned_damage(
            warehouse, 80.0, None, DamageType::Unresistable, HostDeathType::Normal, None,
            &DamageHitContext::default(),
        ).unwrap();
        assert_eq!(
            world.host_object(warehouse).unwrap().active_body_ledger.body_damage_state,
            generals_sim::object::BodyDamageType::ReallyDamaged,
        );
        let _ = world.update_support_states(&[collector], 1.0 / 30.0);
        assert_eq!(world.host_object(warehouse).unwrap().work.docking.active_docker, None);
    }
    assert!(inside.host_object(collector).is_none_or(|unit| !unit.is_alive()));
    let survivor = approaching.host_object(collector).unwrap();
    assert!(survivor.is_alive());
    assert!(survivor.work.supply.force_pending);
}

#[test]
fn warehouse_crippling_self_heals_after_suppression() {
    use crate::game_logic::DockKind;
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::Neutral, "N", false));
    let mut warehouse = ThingTemplate::new("SupplyWarehouse");
    warehouse
        .add_kind_of(KindOf::SupplySource)
        .set_health(1000.0);
    warehouse.docking.dock_kind = DockKind::SupplyWarehouse;
    logic.definitions.templates.insert(warehouse.name.clone(), warehouse);
    let id = logic
        .create_object("SupplyWarehouse", Team::Neutral, Vec3::ZERO)
        .expect("warehouse");
    logic.set_current_frame(1);
    logic.update_supply_warehouse_crippling().unwrap();
    {
        let obj = logic.host_object_mut(id).expect("wh");
        obj.active_body_ledger.health.current = 200.0;
        obj.refresh_model_condition_bits();
    }
    logic.set_current_frame(2);
    logic.update_supply_warehouse_crippling().unwrap();
    let after_hit = logic.host_object(id).expect("hit").active_body_ledger.health.current;
    assert!(
        (after_hit - 200.0).abs() < 0.01,
        "suppressed immediately after damage"
    );
    logic.set_current_frame(92);
    logic.update_supply_warehouse_crippling().unwrap();
    let after_heal = logic.host_object(id).expect("heal").active_body_ledger.health.current;
    assert!(
        after_heal > 200.0,
        "C++ SelfHealAmount=5 after 90f suppression, after={after_heal}"
    );
}

#[test]
fn warehouse_action_does_not_debit_when_collector_already_at_max_boxes() {
    use crate::game_logic::{DockKind, SupplyTruckMetadata, SupplyTruckState};

    let mut logic = GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 0;
    logic.add_player(player);

    let mut truck = ThingTemplate::new("AmericaVehicleChinook");
    truck.add_kind_of(KindOf::Harvester).set_health(100.0);
    truck.docking.supply_truck_metadata = Some(SupplyTruckMetadata {
        max_boxes: 4,
        warehouse_scan_distance: 700.0,
        warehouse_delay_frames: 0,
        center_delay_frames: 0,
        upgraded_supply_boost: 0,
    });
    logic.definitions.templates.insert(truck.name.clone(), truck);

    let mut warehouse = ThingTemplate::new("LastBoxWarehouse");
    warehouse
        .add_kind_of(KindOf::SupplySource)
        .set_health(100.0);
    warehouse.docking.dock_kind = DockKind::SupplyWarehouse;
    warehouse.docking.dock_starting_boxes = Some(1);
    warehouse.docking.dock_delete_when_empty = true;
    logic.definitions.templates.insert(warehouse.name.clone(), warehouse);

    let source = logic
        .create_object("LastBoxWarehouse", Team::Neutral, Vec3::new(2.0, 0.0, 0.0))
        .expect("warehouse");
    {
        let warehouse = logic.host_object_mut(source).expect("warehouse mut");
        warehouse.set_warehouse_boxes(1);
    }

    let collector_id = logic
        .create_object_for_player("AmericaVehicleChinook", 0, Vec3::ZERO)
        .expect("collector");
    {
        let (collector, attack_events) = logic
            .host_object_and_attack_events_mut(collector_id)
            .expect("collector mut");
        collector.set_target(
            Some(source),
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        collector.set_ai_state(
            AIState::Gathering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        collector.work.supply.truck_state = SupplyTruckState::DockingWarehouse;
        collector.work.supply.next_dock_action_frame = 0;
        collector.set_carried_supply_boxes(4);
    }

    let _ = logic.update_support_states(&[collector_id, source], 1.0 / 30.0);

    let cargo = logic
        .host_object(collector_id)
        .expect("collector after").carried_supply_boxes();
    assert_eq!(
        cargo,
        4,
        "already-full collector must not gain another box"
    );
    let warehouse = logic
        .host_object(source)
        .expect("warehouse must survive gainOneBox take-back");
    assert!(
        warehouse.is_alive(),
        "C++ take-back must not deleteWhenEmpty the last box"
    );
    assert_eq!(
        warehouse.warehouse_boxes(), 1,
        "warehouse must keep the box when gainOneBox fails"
    );
    assert_eq!(
        warehouse.work.supply.drawable_boxes, 1,
        "C++ updateDrawableSupplyStatus must not drop a crate that was taken back"
    );
}
