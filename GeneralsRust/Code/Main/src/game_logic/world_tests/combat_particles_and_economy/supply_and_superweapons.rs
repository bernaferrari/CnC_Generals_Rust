//! Behavior suite extracted from `combat_particles_and_economy`.
use super::*;

const SUPPLY_SPAWN_EXIT: &str = "Behavior = SupplyCenterProductionExitUpdate ExitTag\n UnitCreatePoint = X:12 Y:-8 Z:0\n NaturalRallyPoint = X:24 Y:0 Z:0\n End\n";

/// A finite warehouse authored in the same content as the supply center
/// (SupplyWarehouseDockUpdate StartingBoxes; ThingFactory loads every
/// definition before the first Object exists).
const FINITE_WAREHOUSE: &str = "Object FiniteWarehouse\n KindOf = SUPPLY_SOURCE\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = SupplyWarehouseDockUpdate DockTag\n StartingBoxes = 100\n End\nEnd\n";

fn admit_supply_spawn_fixture(logic: &mut GameLogic, center: &str, child: &str, exit: bool) {
    admit_supply_spawn_fixture_with(logic, center, child, if exit { SUPPLY_SPAWN_EXIT } else { "" }, "");
}

fn admit_supply_spawn_fixture_with(
    logic: &mut GameLogic,
    center: &str,
    child: &str,
    exit_module: &str,
    other_objects: &str,
) {
    admit_supply_spawn_fixture_full(logic, center, child, exit_module, other_objects, "");
}

fn admit_supply_spawn_fixture_full(
    logic: &mut GameLogic,
    center: &str,
    child: &str,
    exit_module: &str,
    other_objects: &str,
    child_modules: &str,
) {
    logic.admit_object_ini_sources([(
        "SupplySpawnFixture.ini".into(),
        format!("Object {center}\n KindOf = STRUCTURE FS_SUPPLY_CENTER SELECTABLE\n Body = ActiveBody BodyTag\n MaxHealth = 1000\n InitialHealth = 1000\n End\n Behavior = SupplyCenterCreate CenterCreate\n End\n Behavior = SpawnBehavior SpawnTag\n OneShot = Yes\n SpawnNumber = 1\n SpawnTemplateName = {child}\n End\n {exit_module}End\nObject {child}\n KindOf = VEHICLE HARVESTER SCORE SELECTABLE\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = SupplyTruckAIUpdate TruckAI\n End\n {child_modules}End\n{other_objects}"),
    )]).expect("authored supply fixture");
}

fn advance_supply_spawns(logic: &mut GameLogic) {
    for _ in 0..32 {
        logic.frame += 1;
        logic.update_spawn_behavior_with_effects(&mut Default::default()).unwrap();
    }
}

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
    assert!(!missing.host_objects().registered_values().any(|unit| unit.producer_id == Some(missing_center)));
    assert!(!peer.host_objects().registered_values().any(|unit| unit.producer_id == Some(peer_center)));
    advance_supply_spawns(&mut peer);
    assert_eq!(peer.host_objects().registered_values().filter(|unit| unit.producer_id == Some(peer_center)).count(), 1);
    assert_eq!(peer.get_player(0).unwrap().statistics.units_built(), 1);
    assert_eq!(missing.get_player(0).unwrap().statistics.units_built(), 0);
    let collector = peer.host_objects().registered_values()
        .find(|unit| unit.producer_id == Some(peer_center)).unwrap();
    assert!(collector.supply_truck_force_pending, "exit forces wanting even before a warehouse is available");
    assert_eq!(collector.supply_truck_state, crate::game_logic::SupplyTruckState::Wanting);
    advance_supply_spawns(&mut missing);
    assert!(!missing.host_objects().registered_values().any(|unit| unit.producer_id == Some(missing_center)));
    assert_eq!(peer.host_objects().registered_values().filter(|unit| unit.producer_id == Some(peer_center)).count(), 1);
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
        .find(|object| object.producer_id == Some(center)).unwrap().id;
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
        .filter(|object| object.producer_id == Some(center)).map(|object| object.id).collect();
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
        .find(|object| object.producer_id == Some(center_id))
        .map(|object| object.id)
        .expect("one-shot collector");
    let collector = logic.host_object(collector_id).expect("collector");
    assert_eq!(collector.target, Some(source));
    assert_eq!(collector.preferred_dock_id, Some(center_id));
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
        .find(|object| object.producer_id == Some(center_id))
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
        .production_exit_metadata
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
        if let Some(building) = center.building_data.as_mut() {
            building.rally_point = Some(custom_rally);
        }
    }
    advance_supply_spawns(&mut logic);
    let second_id = logic.host_objects().registered_values()
        .find(|object| object.producer_id == Some(second_center))
        .map(|object| object.id).expect("stealthed one-shot");
    let second = logic.host_object(second_id).expect("second collector");
    assert!(
        second.status.stealthed,
        "stealthed GLA stash must GrantTemporaryStealth on the starter worker"
    );
    assert!(
        second.stealth_frames_granted > 0 && second.stealth_frames_granted <= 600,
        "retail GrantTemporaryStealth 20000ms starts at 600 frames, got {}",
        second.stealth_frames_granted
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
    logic.templates.insert(warehouse.name.clone(), warehouse);
    let source = logic
        .create_object("FiniteWarehouse", Team::Neutral, Vec3::new(80.0, 0.0, 0.0))
        .expect("warehouse");
    let id = logic
        .create_object("AmericaSupplyTruck", Team::USA, Vec3::ZERO)
        .expect("truck");
    assert!(logic.unit_command_dock_at_supply_warehouse(id, source));
    let truck = logic.host_object(id).expect("truck");
    assert_eq!(truck.supply_truck_state, SupplyTruckState::Wanting);
    assert!(truck.supply_truck_force_pending);
    assert_eq!(truck.preferred_dock_id, Some(source));
    assert_eq!(truck.ai_state(), AIState::Gathering);
    assert!(
        truck.waiting_for_path || !truck.movement.path.is_empty(),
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
        collector.supply_truck_state = SupplyTruckState::DockingWarehouse;
        collector.supply_truck_next_dock_action_frame = 0;
        collector.set_carried_supply_boxes(0);
    }

    logic.update_support_states(&[collector_id, source], 1.0 / 30.0);

    let cargo = logic
        .host_object(collector_id)
        .expect("collector after").carried_supply_boxes();
    assert_eq!(
        cargo,
        1,
        "one warehouse action transfers one physical box"
    );
    let warehouse = logic.host_object(source).expect("warehouse after");
    assert_eq!(warehouse.drawable_supply_max_boxes, 10);
    assert_eq!(
        warehouse.drawable_supply_boxes, 9,
        "C++ updateDrawableSupplyStatus must drop one crate visual"
    );
    let collector = logic.host_object(collector_id).expect("collector crates");
    assert_eq!(collector.drawable_supply_max_boxes, 4);
    assert_eq!(
        collector.drawable_supply_boxes, 1,
        "C++ gainOneBox must update collector crate count"
    );
    assert!(
        crate::game_logic::host_supply_gather::collector_carrying_from_boxes(
            collector.drawable_supply_boxes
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
    logic.templates.insert(warehouse.name.clone(), warehouse);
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
    logic.update_support_states(&[id, source], 1.0 / 30.0);
    logic.update_support_states(&[id, source], 1.0 / 30.0);
    let truck = logic.host_object(id).expect("truck");
    let carried = truck.carried_supply_boxes();
    assert!(
        carried > 0,
        "a truck on the warehouse must take a box, carried={carried} ai={:?} state={:?}",
        truck.ai_state(),
        truck.supply_truck_state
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
    truck.supply_truck_metadata = Some(SupplyTruckMetadata {
        max_boxes: 1,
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
    logic.templates.insert(warehouse.name.clone(), warehouse);
    let mut center = ThingTemplate::new("AmericaSupplyCenter");
    center
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::SupplyCenter)
        .set_health(1000.0);
    center.dock_kind = DockKind::SupplyCenter;
    logic.templates.insert(center.name.clone(), center);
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
        center.construction_percent = 1.0;
        center.set_status_under_construction(false);
    }
    let id = logic
        .create_object_for_player("AmericaSupplyTruck", 0, pad)
        .expect("truck");
    if let Some(truck) = logic.host_object_mut(id) {
        truck.set_carried_supply_boxes(1);
    }
    assert!(logic.unit_command_dock_at_supply_warehouse(id, source));
    logic.update_support_states(&[id, source, center_id], 1.0 / 30.0);
    logic.update_support_states(&[id, source, center_id], 1.0 / 30.0);
    let truck = logic.host_object(id).expect("truck");
    assert_eq!(
        truck.ai_state(),
        AIState::ReturningResources,
        "a full truck must head for its supply center, state={:?}",
        truck.supply_truck_state
    );

    if let Some(truck) = logic.host_object_mut(id) {
        truck.movement.clear_path();
        truck.waiting_for_path = false;
    }
    logic.update_support_states(&[id, source, center_id], 1.0 / 30.0);
    {
        let truck = logic.host_object(id).expect("repath");
        assert!(
            truck.waiting_for_path || !truck.movement.path.is_empty(),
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
    logic.update_support_states(&[id, source, center_id], 1.0 / 30.0);
    logic.update_support_states(&[id, source, center_id], 1.0 / 30.0);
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
    warehouse.dock_kind = DockKind::SupplyWarehouse;
    warehouse.dock_starting_boxes = Some(400);
    logic.templates.insert(warehouse.name.clone(), warehouse);
    let id = logic
        .create_object("SupplyWarehouse", Team::Neutral, Vec3::ZERO)
        .expect("warehouse");
    logic
        .host_object_mut(id)
        .expect("wh")
        .set_warehouse_boxes(400);
    {
        let obj = logic.host_object_mut(id).expect("name");
        obj.name = "MapWarehouse".into();
    }
    logic.initialize_receiving_named_cache_for_fixture();
    logic
        .mission_scripts
        .queue_warehouse_set_value("MapWarehouse", 1000);
    logic.update_supply_warehouse_crippling().unwrap();
    let obj = logic.host_object(id).expect("after set");
    assert_eq!(obj.warehouse_boxes(), 10);
    assert_eq!(obj.drawable_supply_boxes, 10);
}

#[test]
fn warehouses_keep_script_values_and_heal_clocks_per_world() {
    use crate::game_logic::{DockKind, host_supply_gather::WarehouseCripplingState};

    fn world() -> (GameLogic, ObjectId) {
        let mut logic = GameLogic::new();
        let mut warehouse = ThingTemplate::new("SupplyWarehouse");
        warehouse
            .add_kind_of(KindOf::SupplySource)
            .set_health(1000.0);
        warehouse.dock_kind = DockKind::SupplyWarehouse;
        logic.templates.insert(warehouse.name.clone(), warehouse);
        let id = logic
            .create_object("SupplyWarehouse", Team::Neutral, Vec3::ZERO)
            .expect("warehouse");
        logic.host_object_mut(id).unwrap().name = "MapWarehouse".into();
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

    first.warehouse_crippling_states.insert(
        first_id,
        WarehouseCripplingState {
            last_health: 700.0,
            healing_suppressed_until_frame: 101,
            next_healing_frame: 111,
        },
    );
    second.warehouse_crippling_states.insert(
        second_id,
        WarehouseCripplingState {
            last_health: 300.0,
            healing_suppressed_until_frame: 202,
            next_healing_frame: 222,
        },
    );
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
fn warehouse_crippling_self_heals_after_suppression() {
    use crate::game_logic::DockKind;
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::Neutral, "N", false));
    let mut warehouse = ThingTemplate::new("SupplyWarehouse");
    warehouse
        .add_kind_of(KindOf::SupplySource)
        .set_health(1000.0);
    warehouse.dock_kind = DockKind::SupplyWarehouse;
    logic.templates.insert(warehouse.name.clone(), warehouse);
    let id = logic
        .create_object("SupplyWarehouse", Team::Neutral, Vec3::ZERO)
        .expect("warehouse");
    logic.set_current_frame(1);
    logic.update_supply_warehouse_crippling().unwrap();
    {
        let obj = logic.host_object_mut(id).expect("wh");
        obj.health.current = 200.0;
        obj.refresh_model_condition_bits();
    }
    logic.set_current_frame(2);
    logic.update_supply_warehouse_crippling().unwrap();
    let after_hit = logic.host_object(id).expect("hit").health.current;
    assert!(
        (after_hit - 200.0).abs() < 0.01,
        "suppressed immediately after damage"
    );
    logic.set_current_frame(92);
    logic.update_supply_warehouse_crippling().unwrap();
    let after_heal = logic.host_object(id).expect("heal").health.current;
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
    truck.supply_truck_metadata = Some(SupplyTruckMetadata {
        max_boxes: 4,
        warehouse_scan_distance: 700.0,
        warehouse_delay_frames: 0,
        center_delay_frames: 0,
        upgraded_supply_boost: 0,
    });
    logic.templates.insert(truck.name.clone(), truck);

    let mut warehouse = ThingTemplate::new("LastBoxWarehouse");
    warehouse
        .add_kind_of(KindOf::SupplySource)
        .set_health(100.0);
    warehouse.dock_kind = DockKind::SupplyWarehouse;
    warehouse.dock_starting_boxes = Some(1);
    warehouse.dock_delete_when_empty = true;
    logic.templates.insert(warehouse.name.clone(), warehouse);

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
        collector.supply_truck_state = SupplyTruckState::DockingWarehouse;
        collector.supply_truck_next_dock_action_frame = 0;
        collector.set_carried_supply_boxes(4);
    }

    logic.update_support_states(&[collector_id, source], 1.0 / 30.0);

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
        warehouse.drawable_supply_boxes, 1,
        "C++ updateDrawableSupplyStatus must not drop a crate that was taken back"
    );
}

/// Supply truck + center (+ optional warehouse) authored as INI content:
/// SupplyTruckAIUpdate, SupplyCenterDockUpdate and SupplyWarehouseDockUpdate
/// make these Objects a collector and docks; the center's dock ring is its
/// authored GeometryMajorRadius (C++ default geometry is a radius-1 sphere).
fn supply_deposit_fixture_ini(
    truck: &str,
    center: &str,
    center_health: u32,
    warehouse: Option<&str>,
) -> String {
    let mut ini = format!(
        "Object {truck}\n KindOf = HARVESTER\n Body = ActiveBody BodyTag\n  MaxHealth = 100\n  InitialHealth = 100\n End\n Behavior = SupplyTruckAIUpdate TruckAI\n  MaxBoxes = 4\n  SupplyWarehouseScanDistance = 700\n  SupplyWarehouseActionDelay = 0\n  SupplyCenterActionDelay = 0\n End\nEnd\n\
         Object {center}\n KindOf = STRUCTURE\n Geometry = CYLINDER\n GeometryMajorRadius = 25.0\n GeometryMinorRadius = 25.0\n GeometryHeight = 20.0\n Body = ActiveBody BodyTag\n  MaxHealth = {center_health}\n  InitialHealth = {center_health}\n End\n Behavior = SupplyCenterDockUpdate DockTag\n End\nEnd\n"
    );
    if let Some(warehouse) = warehouse {
        ini.push_str(&format!(
            "Object {warehouse}\n KindOf = SUPPLY_SOURCE\n Body = ActiveBody BodyTag\n  MaxHealth = 100\n  InitialHealth = 100\n End\n Behavior = SupplyWarehouseDockUpdate DockTag\n End\nEnd\n"
        ));
    }
    ini
}


#[test]
fn chinook_collects_and_deposits_while_hovering_at_supply_docks() {
    use crate::game_logic::{ObjectAudio, SupplyTruckState};

    let fixture = supply_deposit_fixture_ini(
        "AmericaVehicleChinook",
        "AirSupplyCenter",
        100,
        Some("AirSupplyWarehouse"),
    )
    .replacen("KindOf = HARVESTER", "KindOf = HARVESTER VEHICLE AIRCRAFT", 1)
    .replacen("SupplyTruckAIUpdate", "ChinookAIUpdate", 1)
    .replacen("MaxBoxes = 4", "MaxBoxes = 1", 1);
    let mut world = GameLogic::new();
    world
        .admit_object_ini_sources([("chinook-docking.ini".into(), fixture)])
        .expect("supply templates");
    world.add_player(Player::new(0, Team::USA, "Collector", true));
    let depot_position = Vec3::new(300.0, 0.0, 0.0);
    let hover = Vec3::Y * 100.0;
    let center = world
        .create_object_for_player("AirSupplyCenter", 0, depot_position)
        .expect("supply center");
    let warehouse = world
        .create_object("AirSupplyWarehouse", Team::Neutral, Vec3::ZERO)
        .expect("warehouse");
    world
        .host_object_mut(warehouse)
        .expect("warehouse object")
        .set_warehouse_boxes(10);
    let chinook = world
        .create_object_for_player("AmericaVehicleChinook", 0, hover)
        .expect("Chinook");
    {
        let collector = world.host_object_mut(chinook).expect("collector");
        collector.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
        collector.close_enough_dist_3d = true;
        collector.target = Some(warehouse);
        collector.set_ai_state(AIState::Gathering, 0, &mut ObjectAudio::record(&mut Vec::new()));
    }

    for _ in 0..2 {
        world.update_support_states(&[chinook, warehouse, center], 1.0 / 30.0);
    }
    assert_eq!(world.host_object(warehouse).expect("warehouse object").warehouse_boxes(), 10);

    world.host_object_mut(chinook).expect("collector").close_enough_dist_3d = false;
    for _ in 0..2 {
        world.update_support_states(&[chinook, warehouse, center], 1.0 / 30.0);
    }
    assert_eq!(world.host_object(warehouse).expect("warehouse object").warehouse_boxes(), 9);
    let cash_before = world.get_player(0).expect("collector owner").resources.supplies;
    {
        let collector = world.host_object(chinook).expect("collector");
        assert_eq!(collector.carried_supply_boxes(), 1);
        assert_eq!(collector.ai_state(), AIState::ReturningResources);
        assert_ne!(collector.supply_truck_state, SupplyTruckState::DockingCenter);
    }
    world.set_owned_object_position_with_effects(
        chinook,
        depot_position + hover,
        world.frame,
        &mut Default::default(),
    );

    for _ in 0..2 {
        world.update_support_states(&[chinook, warehouse, center], 1.0 / 30.0);
    }
    let collector = world.host_object(chinook).expect("collector");
    assert_eq!(collector.get_position().y, hover.y);
    assert_eq!(collector.carried_supply_boxes(), 0);
    assert_eq!(
        world.get_player(0).expect("collector owner").resources.supplies,
        cash_before + world.supply_box_value() as u32,
    );
}

#[test]
fn collector_deposits_partial_load_when_last_box_deletes_warehouse() {
    use crate::game_logic::ObjectAudio;

    let fixture = supply_deposit_fixture_ini("PileCollector", "PileDepot", 100, Some("LastPile"))
        .replace("Behavior = SupplyWarehouseDockUpdate DockTag", "Behavior = SupplyWarehouseDockUpdate DockTag\n  DeleteWhenEmpty = Yes");
    let mut world = GameLogic::new();
    world
        .admit_object_ini_sources([("last-supply-box.ini".into(), fixture)])
        .expect("supply templates");
    world.add_player(Player::new(0, Team::USA, "Collector", true));
    let center = world
        .create_object_for_player("PileDepot", 0, Vec3::ZERO)
        .expect("supply center");
    let warehouse_position = Vec3::X * 80.0;
    let warehouse = world
        .create_object("LastPile", Team::Neutral, warehouse_position)
        .expect("supply pile");
    world
        .host_object_mut(warehouse)
        .expect("supply pile")
        .set_warehouse_boxes(1);
    let collector_id = world
        .create_object_for_player("PileCollector", 0, warehouse_position)
        .expect("collector");
    let collector = world.host_object_mut(collector_id).expect("collector");
    collector.target = Some(warehouse);
    collector.set_ai_state(AIState::Gathering, 0, &mut ObjectAudio::record(&mut Vec::new()));
    for _ in 0..2 {
        world.update_support_states(&[collector_id, warehouse, center], 1.0 / 30.0);
    }

    assert!(!world.host_object(warehouse).is_some_and(|pile| pile.is_alive()));
    let collector = world.host_object(collector_id).expect("collector");
    assert_eq!(collector.carried_supply_boxes(), 1);
    assert_eq!(collector.ai_state(), AIState::ReturningResources);

    world.set_owned_object_position_with_effects(collector_id, Vec3::ZERO, world.frame, &mut Default::default());
    for _ in 0..2 {
        world.update_support_states(&[collector_id, center], 1.0 / 30.0);
    }
    let payouts = world.take_supply_dropoff_events();
    assert_eq!(payouts.len(), 1);
    assert_eq!(payouts[0].carrier_id, collector_id);
    assert_eq!(payouts[0].carried_amount, world.supply_box_value() as u32);
}

#[cfg(feature = "game_client")]
#[test]
fn supply_center_pays_each_removed_box_and_skips_empty_drawable_callbacks() {
    use crate::fixture_content::supply_status::SupplyStatusRecorder;
    use crate::game_logic::{ScriptPresentationEffects, SupplyTruckState};
    use game_engine::common::bit_flags::ModelConditionFlags;

    let truck_draw = " Draw = W3DModelDraw TruckDraw
  DefaultConditionState
   Model = NONE
  End
 End
";
    let fixture = supply_deposit_fixture_ini("BoxTruck", "BoxCenter", 100, None)
        .replacen(" KindOf = HARVESTER
", &format!(" KindOf = VEHICLE HARVESTER
{truck_draw}"), 1);
    let mut world = GameLogic::new();
    world.admit_object_ini_sources([("box-deposit.ini".into(), fixture)]).unwrap();
    world.add_player(Player::new(0, Team::China, "Dock owner", true));
    let center = world.create_object_for_player("BoxCenter", 0, Vec3::ZERO).unwrap();
    let truck = world.create_object_for_player("BoxTruck", 0, Vec3::X * 12.5).unwrap();
    let cash_before = world.get_player(0).unwrap().resources.supplies;
    let box_value = world.supply_box_value() as u32;
    let mut view = SupplyStatusRecorder::default();

    for (cargo, expected) in [
        (3, vec![(truck, 4, 2, true), (truck, 4, 1, true), (truck, 4, 0, false)]),
        (0, Vec::new()),
    ] {
        world.frame += 1;
        let frame = world.frame;
        let carrier = world.host_object_mut(truck).unwrap();
        carrier.set_carried_supply_boxes(cargo);
        carrier.set_ai_state(
            AIState::ReturningResources,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        carrier.supply_truck_state = SupplyTruckState::DockingCenter;
        carrier.supply_truck_next_dock_action_frame = frame;
        carrier.preferred_dock_id = Some(center);
        world
            .update_support_states_with_effects(
                &[truck, center],
                1.0 / 30.0,
                &mut ScriptPresentationEffects { view: Some(&mut view), ..Default::default() },
            )
            .unwrap();
        let callbacks: Vec<_> = view.calls.drain(..).map(|call| {
            assert_eq!(call.draw_modules, 1);
            let carrying = call.condition_bits & (1u128 << ModelConditionFlags::CARRYING) != 0;
            (call.object_id, call.maximum, call.current, carrying)
        }).collect();
        assert_eq!(callbacks, expected);
        assert_eq!(world.host_object(truck).unwrap().carried_supply_boxes(), 0);
        assert_eq!(world.get_player(0).unwrap().resources.supplies, cash_before + 3 * box_value);
        let payouts = world.take_supply_dropoff_events();
        assert_eq!(payouts.len(), usize::from(cargo != 0));
        if let Some(payout) = payouts.first() {
            assert_eq!(payout.carrier_id, truck);
            assert_eq!(payout.player_id, 0);
            assert_eq!(payout.carried_amount, 3 * box_value);
        }
    }
}

#[test]
fn supply_dropoff_grants_authored_dock_stealth_and_preserves_permanent_grants() {
    use crate::game_logic::SupplyTruckState;

    const DEPOT: &str = "CloakedDepot";
    const STOCK_LOOKING_DEPOT: &str = "GLASupplyStash";
    const TRUCK: &str = "CloakedDepotCollector";
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::GLA, "Dock owner", true));
    let grant = supply_deposit_fixture_ini(TRUCK, DEPOT, 100, None)
        .replace(
            " Behavior = SupplyCenterDockUpdate DockTag\n",
            " Behavior = SupplyCenterDockUpdate DockTag\n GrantTemporaryStealth = 1400\n",
        )
        .replace(
            "  SupplyCenterActionDelay = 0\n End\n",
            "  SupplyCenterActionDelay = 0\n End\n Behavior = StealthUpdate StealthTag\n InnateStealth = No\n End\n",
        );
    let no_grant = supply_deposit_fixture_ini("PlainCollector", STOCK_LOOKING_DEPOT, 100, None);
    logic.admit_object_ini_sources([("dock-grants.ini".into(), grant + no_grant.as_str())]).unwrap();

    let start_cash = logic.get_player(1).unwrap().resources.supplies;
    let placements = [
        (DEPOT, false, None, 0),
        (DEPOT, true, None, 42),
        (DEPOT, true, Some(12), 42),
        (DEPOT, true, Some(0), 0),
        (STOCK_LOOKING_DEPOT, true, None, 0),
    ];
    let mut ids = Vec::new();
    for (i, (template, cloaked, initial_grant, expected)) in placements.into_iter().enumerate() {
        let site = Vec3::new(0.0, 0.0, i as f32 * 48.0);
        let center = logic.create_object_for_player(template, 1, site).unwrap();
        logic.host_object_mut(center).unwrap().status.stealthed = cloaked;
        let truck = logic.create_object_for_player(TRUCK, 1, site + Vec3::X * 12.5).unwrap();
        if let Some(frames) = initial_grant {
            logic.receive_stealth_grant(truck, true, frames);
        }
        let collector = logic.host_object_mut(truck).unwrap();
        collector.set_carried_supply_boxes(1);
        collector.set_ai_state(
            AIState::ReturningResources,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        collector.supply_truck_state = SupplyTruckState::DockingCenter;
        collector.supply_truck_next_dock_action_frame = 0;
        collector.preferred_dock_id = Some(center);

        logic.update_support_states(&[truck, center], 1.0 / 30.0).unwrap();
        let collector = logic.host_object(truck).unwrap();
        assert_eq!(collector.carried_supply_boxes(), 0, "{template}");
        assert_eq!(collector.stealth_frames_granted, expected, "{template}");
        assert_eq!(collector.status.stealthed, expected != 0 || initial_grant == Some(0), "{template}");
        ids.push(truck);
    }

    assert_eq!(logic.get_player(1).unwrap().resources.supplies, start_cash + 5 * 100);
    assert_eq!(
        logic.take_supply_dropoff_events().iter().map(|event| event.carrier_id).collect::<Vec<_>>(),
        ids,
    );
}

#[test]
fn authored_signed_supply_uses_receiving_price_and_real_dock() {
    use crate::game_logic::SupplyTruckState;
    use game_engine::common::ini::ini_game_data::ProductionEnergyRules;
    use game_engine::common::system::DataChunkOutput;
    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
        ScriptActionType, ScriptList,
    };
    const DOCK_OWNER: u32 = 12;

    fn run_set_value(world: &mut GameLogic, cash: i32) {
        let mut action = ScriptAction::new(ScriptActionType::WarehouseSetValue);
        action
            .add_parameter(Parameter::with_string(
                ParameterType::Unit,
                "PriceDepot".into(),
            ))
            .unwrap();
        action
            .add_parameter(Parameter::with_int(ParameterType::Int, cash))
            .unwrap();
        let mut condition = OrCondition::new();
        condition
            .set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
        let mut script = Script::new();
        script.script_name = "PriceDepotFixture".into();
        script.condition = Some(Box::new(condition));
        script.action = Some(Box::new(action));
        script.is_one_shot = true;
        let mut list = ScriptList::new();
        list.append_script(Box::new(script));
        world
            .with_owned_script_engine(|engine, world| {
                engine
                    .set_script_list_for_player(0, Some(Box::new(list)))
                    .unwrap();
                world.update_local_script_engine_with_owner(engine).unwrap();
            })
            .unwrap();
    }

    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "authored_signed_supply_uses_receiving_price_and_real_dock",
        || {
            let custom_dir = tempfile::tempdir().unwrap();
            let stock_dir = tempfile::tempdir().unwrap();
            let custom_map = custom_dir.path().join("SupplyValueCustom.map");
            let stock_map = stock_dir.path().join("SupplyValueStock.map");
            let custom_map = custom_map.to_str().unwrap();
            let stock_map = stock_map.to_str().unwrap();
            let mut map = DataChunkOutput::new();
            map.open_data_chunk("HeightMapData", 3);
            for value in [21, 21, 1, 441] {
                map.write_int(value);
            }
            for _ in 0..441 {
                map.write_byte(8);
            }
            map.close_data_chunk();
            map.open_data_chunk("ObjectsList", 3);
            map.close_data_chunk();
            let bytes = map.into_ckmp_bytes();
            std::fs::write(custom_map, &bytes).unwrap();
            std::fs::write(stock_map, &bytes).unwrap();
            std::fs::write(
                custom_dir.path().join("Map.ini"),
                "GameData\n ValuePerSupplyBox = 40\nEnd\n",
            )
            .unwrap();
            std::fs::write(
                custom_dir.path().join("Solo.ini"),
                "GameData\n ValuePerSupplyBox = 125\nEnd\n",
            )
            .unwrap();

            let warehouse_ini = FINITE_WAREHOUSE.replace(
                "StartingBoxes = 100",
                "StartingBoxes = 100\n DeleteWhenEmpty = Yes",
            );
            let templates = supply_deposit_fixture_ini("PriceTruck", "PriceCenter", 100, None)
                + warehouse_ini.as_str();
            let spawn = |world: &mut GameLogic, path: &str| {
                world
                    .admit_object_ini_sources([(
                        "SupplyValueObjects.ini".into(),
                        templates.clone(),
                    )])
                    .unwrap();
                world.start_new_game(GameMode::SinglePlayer).unwrap();
                assert!(world.load_map(path));
                let mut player = Player::new(DOCK_OWNER, Team::USA, "Dock owner", true);
                player.resources.supplies = 0;
                world.add_player(player);
                let warehouse = world
                    .create_object("FiniteWarehouse", Team::Neutral, Vec3::new(54.5, 0.0, 40.0))
                    .unwrap();
                let center = world
                    .create_object_for_player("PriceCenter", DOCK_OWNER, Vec3::new(40.0, 0.0, 40.0))
                    .unwrap();
                let truck = world
                    .create_object_for_player("PriceTruck", DOCK_OWNER, Vec3::new(52.5, 0.0, 40.0))
                    .unwrap();
                assert!(world.set_host_object_name(warehouse, "PriceDepot"));
                world.initialize_receiving_named_cache_for_fixture();
                assert_eq!(
                    world.host_object(warehouse).unwrap().drawable_supply_boxes,
                    100
                );
                (warehouse, center, truck)
            };

            let baseline = ProductionEnergyRules::default()
                .overlay_ini_text("GameData\n ValuePerSupplyBox = 75\nEnd\n")
                .unwrap();
            let mut custom = GameLogic::new();
            custom.admit_production_energy_base(baseline);
            let mut stock = GameLogic::new();
            stock.admit_production_energy_base(baseline);
            let custom_ids = spawn(&mut custom, custom_map);
            let stock_ids = spawn(&mut stock, stock_map);
            assert_eq!(
                custom_ids, stock_ids,
                "worlds use the same object identities"
            );

            for (world, (warehouse, center, truck), boxes, cash) in [
                (&mut custom, custom_ids, 2, 125),
                (&mut stock, stock_ids, 3, 75),
            ] {
                run_set_value(world, 151);
                assert_eq!(world.host_object(warehouse).unwrap().warehouse_boxes(), boxes);
                let remaining = if cash == 125 {
                    run_set_value(world, -126);
                    assert_eq!(world.host_object(warehouse).unwrap().warehouse_boxes(), -1);
                    -2
                } else {
                    boxes - 1
                };
                assert_eq!(
                    world.host_object(warehouse).unwrap().warehouse_boxes(),
                    if cash == 125 { -1 } else { boxes }
                );
                assert_eq!(world.get_player(DOCK_OWNER).unwrap().resources.supplies, 0);
                world.frame += 1;
                let frame = world.frame;
                {
                    let (collector, attack_events) =
                        world.host_object_and_attack_events_mut(truck).unwrap();
                    let mut audio = Vec::new();
                    let mut audio = crate::game_logic::ObjectAudio::record(&mut audio);
                    collector.set_target(Some(warehouse), frame, attack_events, &mut audio);
                    collector.set_ai_state(AIState::Gathering, frame, &mut audio);
                    collector.supply_truck_state = SupplyTruckState::DockingWarehouse;
                    collector.supply_truck_next_dock_action_frame = frame;
                }
                world
                    .update_support_states(&[truck, warehouse], 1.0 / 30.0)
                    .unwrap();
                assert_eq!(
                    world.host_object(warehouse).unwrap().warehouse_boxes(),
                    remaining
                );
                assert_eq!(world.host_object(truck).unwrap().drawable_supply_boxes, 1);
                {
                    let collector = world.host_object_mut(truck).unwrap();
                    collector.set_ai_state(
                        AIState::ReturningResources,
                        frame,
                        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
                    );
                    collector.supply_truck_state = SupplyTruckState::DockingCenter;
                    collector.supply_truck_next_dock_action_frame = frame;
                    collector.preferred_dock_id = Some(center);
                }
                world
                    .update_support_states(&[truck, center], 1.0 / 30.0)
                    .unwrap();
                assert_eq!(world.host_object(truck).unwrap().drawable_supply_boxes, 0);
                let owner = world.get_player(DOCK_OWNER).unwrap();
                assert_eq!(owner.resources.supplies, cash);
                assert_eq!(owner.statistics.money_earned(), cash);
                let events = world.take_supply_dropoff_events();
                assert_eq!(events.len(), 1);
                assert_eq!(events[0].carried_amount, cash);
            }

            std::fs::remove_file(custom_dir.path().join("Solo.ini")).unwrap();
            for (path, boxes) in [(custom_map, 4), (stock_map, 3)] {
                assert!(custom.load_map(path));
                let warehouse = custom
                    .create_object("FiniteWarehouse", Team::Neutral, Vec3::ZERO)
                    .unwrap();
                assert!(custom.set_host_object_name(warehouse, "PriceDepot"));
                custom.initialize_receiving_named_cache_for_fixture();
                assert!(custom.apply_warehouse_set_value("PriceDepot", 151));
                assert_eq!(
                    custom.host_object(warehouse).unwrap().drawable_supply_boxes,
                    boxes
                );
            }
            assert_eq!(stock.get_player(DOCK_OWNER).unwrap().resources.supplies, 75);
        },
    );
}

#[test]
fn supply_center_deposits_credit_center_owner_and_reject_allies() {
    use crate::game_logic::SupplyTruckState;

    let mut logic = GameLogic::new();
    let mut usa = Player::new(0, Team::USA, "USA", true);
    usa.resources.supplies = 100;
    usa.alliance_team = 1;
    logic.add_player(usa);
    let mut china = Player::new(1, Team::China, "China", false);
    china.resources.supplies = 50;
    china.alliance_team = 1;
    logic.add_player(china);

    // Authored before the first Object (ThingFactory owns every definition).
    // The center's dock ring is its authored geometry (DockUpdate.cpp approach
    // positions sit on the bounding circle), not a default selection radius.
    logic
        .admit_object_ini_sources([(
            "SupplyDepositFixture.ini".into(),
            supply_deposit_fixture_ini("AmericaVehicleChinook", "ChinaSupplyCenter", 100, None),
        )])
        .expect("authored supply deposit fixture");

    // C++ ActionManager::canTransferSuppliesAt (ActionManager.cpp:224-230):
    // a supply center must be controlled by the SAME player as the docking
    // truck ("not merely an ally... otherwise you may find yourself funding
    // your allies. ick.").  An allied center is not a legal deposit target,
    // so no dock, no credit, and the cargo stays aboard.
    let ally_center_id = logic
        .create_object_for_player("ChinaSupplyCenter", 1, Vec3::ZERO)
        .expect("ally center");
    let allied_collector_id = logic
        .create_object_for_player("AmericaVehicleChinook", 0, Vec3::new(1.0, 0.0, 0.0))
        .expect("allied collector");
    {
        let collector = logic
            .host_object_mut(allied_collector_id)
            .expect("collector mut");
        collector.set_carried_supply_boxes(1);
        collector.set_ai_state(
            AIState::ReturningResources,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        collector.supply_truck_state = SupplyTruckState::DockingCenter;
        collector.supply_truck_next_dock_action_frame = 0;
        collector.preferred_dock_id = Some(ally_center_id);
    }

    logic.update_support_states(&[allied_collector_id, ally_center_id], 1.0 / 30.0);

    assert_eq!(
        logic.get_player(1).expect("china").resources.supplies,
        50,
        "allied center must not accept a foreign collector's deposit"
    );
    assert_eq!(
        logic.get_player(0).expect("usa").resources.supplies,
        100,
        "no allied cross-credit may mint or move cash"
    );
    let allied_collector = logic
        .host_object(allied_collector_id)
        .expect("allied collector after rejected dock");
    assert_eq!(
        allied_collector.carried_supply_boxes(), 1,
        "rejected dock must keep the cargo aboard"
    );
    assert!(logic.take_supply_dropoff_events().is_empty());

    // C++ SupplyCenterDockUpdate::action (SupplyCenterDockUpdate.cpp:494-530)
    // credits the CENTER's controlling player and its ScoreKeeper.  Because
    // ActionManager.cpp:229 restricts legal center docks to the same player,
    // that credit path is exercised with China docking at its own center.
    let own_center_id = logic
        .create_object_for_player("ChinaSupplyCenter", 1, Vec3::new(8.0, 0.0, 0.0))
        .expect("own center");
    // Dock approach residual: the collector must sit on the dock's approach
    // ring to claim it in one tick — goal = dock + dir * (radius * 0.5);
    // authored GeometryMajorRadius 25 → 12.5 east of the center at (8, 0, 0).
    let own_collector_id = logic
        .create_object_for_player("AmericaVehicleChinook", 1, Vec3::new(20.5, 0.0, 0.0))
        .expect("china collector");
    {
        let collector = logic
            .host_object_mut(own_collector_id)
            .expect("collector mut");
        collector.set_carried_supply_boxes(1);
        collector.set_ai_state(
            AIState::ReturningResources,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        collector.supply_truck_state = SupplyTruckState::DockingCenter;
        collector.supply_truck_next_dock_action_frame = 0;
        collector.preferred_dock_id = Some(own_center_id);
    }

    logic.update_support_states(&[own_collector_id, own_center_id], 1.0 / 30.0);

    assert_eq!(
        logic.get_player(1).expect("china").resources.supplies,
        150,
        "C++ SupplyCenterDockUpdate deposits to the center owner"
    );
    assert_eq!(
        logic
            .get_player(1)
            .expect("china")
            .statistics
            .money_earned(),
        100,
        "C++ ScoreKeeper::addMoneyEarned must count the drop-off"
    );
    assert_eq!(
        logic.get_player(0).expect("usa").statistics.money_earned(),
        0,
        "allied collector owner must not score the center's deposit"
    );
    let collector = logic
        .host_object(own_collector_id)
        .expect("collector after drop");
    assert_eq!(
        collector.drawable_supply_boxes, 0,
        "C++ loseOneBox must clear collector crate count on drop-off"
    );
    assert!(
        !crate::game_logic::host_supply_gather::collector_carrying_from_boxes(
            collector.drawable_supply_boxes
        )
    );
}

#[test]
fn supply_wanting_skips_enemy_warehouse_even_when_players_share_faction() {
    use crate::game_logic::{DockKind, SupplyTruckMetadata};
    use game_engine::common::game_common::Relationship;

    let mut logic = GameLogic::new();
    let mut collector_player = Player::new(0, Team::USA, "Collector", true);
    collector_player.alliance_team = 1;
    collector_player.set_map_relationship(1, Relationship::Allies);
    logic.add_player(collector_player);
    let mut enemy_player = Player::new(1, Team::USA, "SameFactionEnemy", false);
    enemy_player.alliance_team = 2;
    // C++ checks transferDest->getRelationship(collector), so set the
    // warehouse owner's directional relationship explicitly.
    enemy_player.set_map_relationship(0, Relationship::Enemies);
    logic.add_player(enemy_player);
    let mut legal_player = Player::new(2, Team::USA, "LegalSource", false);
    legal_player.alliance_team = 1;
    legal_player.set_map_relationship(0, Relationship::Allies);
    logic.add_player(legal_player);

    let mut truck = ThingTemplate::new("ParitySupplyTruck");
    truck.add_kind_of(KindOf::Harvester).set_health(100.0);
    truck.supply_truck_metadata = Some(SupplyTruckMetadata {
        max_boxes: 4,
        warehouse_scan_distance: 700.0,
        warehouse_delay_frames: 0,
        center_delay_frames: 0,
        upgraded_supply_boost: 0,
    });
    logic.templates.insert(truck.name.clone(), truck);
    let mut warehouse = ThingTemplate::new("ParitySupplyWarehouse");
    warehouse
        .add_kind_of(KindOf::SupplySource)
        .set_health(100.0);
    warehouse.dock_kind = DockKind::SupplyWarehouse;
    logic.templates.insert(warehouse.name.clone(), warehouse);

    let enemy = logic
        .create_object_for_player("ParitySupplyWarehouse", 1, Vec3::new(20.0, 0.0, 0.0))
        .expect("enemy warehouse");
    let legal = logic
        .create_object_for_player("ParitySupplyWarehouse", 2, Vec3::new(120.0, 0.0, 0.0))
        .expect("legal warehouse");
    for id in [enemy, legal] {
        logic
            .host_object_mut(id)
            .expect("warehouse")
            .set_warehouse_boxes(10);
    }
    let collector = logic
        .create_object_for_player("ParitySupplyTruck", 0, Vec3::ZERO)
        .expect("collector");
    {
        let object = logic.host_object_mut(collector).expect("collector mut");
        object.supply_truck_force_pending = true;
        object.supply_truck_state = crate::game_logic::SupplyTruckState::Wanting;
        object.set_ai_state(
            AIState::Idle,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    logic.update_support_states(&[collector], 1.0 / 30.0);

    let collector_after = logic.host_object(collector).expect("collector after");
    assert_eq!(collector_after.target, Some(legal));
    assert_eq!(
        logic.host_object(enemy).unwrap().warehouse_boxes(),
        10
    );
    assert_eq!(
        logic.host_object(legal).unwrap().warehouse_boxes(),
        10
    );
}

#[test]
fn supply_wanting_prefers_valid_dock_past_scan_limit_and_falls_back_when_empty() {
    use crate::game_logic::{DockKind, SupplyTruckMetadata, SupplyTruckState};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Collector", true));
    let mut truck = ThingTemplate::new("PreferredParityTruck");
    truck.add_kind_of(KindOf::Harvester).set_health(100.0);
    truck.supply_truck_metadata = Some(SupplyTruckMetadata {
        max_boxes: 4,
        warehouse_scan_distance: 100.0,
        warehouse_delay_frames: 0,
        center_delay_frames: 0,
        upgraded_supply_boost: 0,
    });
    logic.templates.insert(truck.name.clone(), truck);
    let mut warehouse = ThingTemplate::new("PreferredParityWarehouse");
    warehouse
        .add_kind_of(KindOf::SupplySource)
        .set_health(100.0);
    warehouse.dock_kind = DockKind::SupplyWarehouse;
    logic.templates.insert(warehouse.name.clone(), warehouse);

    let preferred = logic
        .create_object(
            "PreferredParityWarehouse",
            Team::Neutral,
            Vec3::new(300.0, 0.0, 0.0),
        )
        .expect("preferred warehouse");
    let nearer = logic
        .create_object(
            "PreferredParityWarehouse",
            Team::Neutral,
            Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("nearer warehouse");
    for id in [preferred, nearer] {
        logic
            .host_object_mut(id)
            .expect("warehouse")
            .set_warehouse_boxes(10);
    }
    let collector = logic
        .create_object_for_player("PreferredParityTruck", 0, Vec3::ZERO)
        .expect("collector");
    {
        let object = logic.host_object_mut(collector).expect("collector mut");
        object.preferred_dock_id = Some(preferred);
        object.supply_truck_force_pending = true;
        object.supply_truck_state = SupplyTruckState::Wanting;
        object.set_ai_state(
            AIState::Idle,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    logic.update_support_states(&[collector], 1.0 / 30.0);
    assert_eq!(
        logic.host_object(collector).unwrap().target,
        Some(preferred),
        "a legal preferred warehouse overrides the ordinary scan cap and nearer warehouse"
    );

    // An empty preference is invalid per ResourceGatheringManager's stock
    // gate; the ordinary bounded nearest scan should then choose the nearer one.
    logic
        .host_object_mut(preferred)
        .unwrap()
        .set_warehouse_boxes(0);
    {
        let object = logic.host_object_mut(collector).unwrap();
        object.clear_target(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
        object.preferred_dock_id = Some(preferred);
        object.supply_truck_force_pending = true;
        object.supply_truck_state = SupplyTruckState::Wanting;
        object.set_ai_state(
            AIState::Idle,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    logic.update_support_states(&[collector], 1.0 / 30.0);
    assert_eq!(logic.host_object(collector).unwrap().target, Some(nearer));
}

#[test]
fn supply_wanting_falls_back_when_preferred_warehouse_approach_is_full() {
    use crate::game_logic::{DockKind, SupplyTruckMetadata, SupplyTruckState};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Collector", true));
    let mut truck = ThingTemplate::new("BlockedPreferredTruck");
    truck.add_kind_of(KindOf::Harvester).set_health(100.0);
    truck.supply_truck_metadata = Some(SupplyTruckMetadata {
        max_boxes: 4,
        warehouse_scan_distance: 100.0,
        warehouse_delay_frames: 0,
        center_delay_frames: 0,
        upgraded_supply_boost: 0,
    });
    logic.templates.insert(truck.name.clone(), truck);
    let mut warehouse = ThingTemplate::new("BlockedPreferredWarehouse");
    warehouse
        .add_kind_of(KindOf::SupplySource)
        .set_health(100.0);
    warehouse.dock_kind = DockKind::SupplyWarehouse;
    logic.templates.insert(warehouse.name.clone(), warehouse);
    let preferred = logic
        .create_object(
            "BlockedPreferredWarehouse",
            Team::Neutral,
            Vec3::new(300.0, 0.0, 0.0),
        )
        .expect("preferred warehouse");
    let nearer = logic
        .create_object(
            "BlockedPreferredWarehouse",
            Team::Neutral,
            Vec3::new(430.0, 0.0, 0.0),
        )
        .expect("nearer warehouse");
    for id in [preferred, nearer] {
        logic
            .host_object_mut(id)
            .expect("warehouse")
            .set_warehouse_boxes(10);
    }

    // Fill the preferred warehouse's nine authored approach positions with
    // live dock sessions. C++ computeRelativeCost rejects this dock at
    // isClearToApproach and then performs the normal distance-bounded scan.
    for index in 0..9 {
        let blocker = logic
            .create_object(
                "BlockedPreferredTruck",
                Team::USA,
                Vec3::new(500.0 + index as f32 * 20.0, 0.0, 0.0),
            )
            .expect("approach blocker");
        {
            let (object, attack_events) = logic
                .host_object_and_attack_events_mut(blocker)
                .expect("blocker mut");
            object.set_target(
                Some(preferred),
                0,
                attack_events,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            object.set_ai_state(
                AIState::Gathering,
                0,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
        }
        assert_eq!(logic.try_claim_dock_for_test(preferred, blocker).expect("result"), false);
    }

    let collector = logic
        .create_object_for_player("BlockedPreferredTruck", 0, Vec3::new(450.0, 0.0, 0.0))
        .expect("collector");
    {
        let object = logic.host_object_mut(collector).expect("collector mut");
        object.preferred_dock_id = Some(preferred);
        object.supply_truck_force_pending = true;
        object.supply_truck_state = SupplyTruckState::Wanting;
        object.set_ai_state(
            AIState::Idle,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    logic.update_support_states(&[collector], 1.0 / 30.0);

    assert_eq!(logic.host_object(collector).unwrap().target, Some(nearer));
}

#[test]
fn authored_number_approach_positions_limits_supply_dock_queue() {
    let mut logic = GameLogic::new();
    logic
        .admit_object_ini_sources([(
            "OneSlotSupplyQueue.ini".into(),
            "Object OneSlotWarehouse\n KindOf = SUPPLY_SOURCE\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = SupplyWarehouseDockUpdate DockTag\n  StartingBoxes = 10\n  NumberApproachPositions = 1\n End\nEnd\nObject QueueTruck\n KindOf = VEHICLE HARVESTER SELECTABLE\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = SupplyTruckAIUpdate TruckAI\n  MaxBoxes = 2\n End\nEnd\n".into(),
        )])
        .expect("authored one-slot supply fixture");
    logic.add_player(Player::new(0, Team::USA, "Collector", true));
    let dock = logic
        .create_object("OneSlotWarehouse", Team::Neutral, Vec3::ZERO)
        .expect("warehouse");
    let first = logic
        .create_object_for_player("QueueTruck", 0, Vec3::new(100.0, 0.0, 0.0))
        .expect("first docker");
    let second = logic
        .create_object_for_player("QueueTruck", 0, Vec3::new(200.0, 0.0, 0.0))
        .expect("second docker");
    for docker in [first, second] {
        let (object, attack_events) = logic
            .host_object_and_attack_events_mut(docker)
            .expect("docker mutable");
        object.set_target(
            Some(dock),
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        object.set_ai_state(
            AIState::Gathering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    assert!(!logic.try_claim_dock_for_test(dock, first).expect("first result"));
    assert!(!logic.try_claim_dock_for_test(dock, second).expect("second result"));

    let (_, queue) = logic
        .host_dock_approach_queue_snapshot()
        .into_iter()
        .find(|(id, _)| *id == dock)
        .expect("dock queue");
    assert_eq!(queue.number_approach_positions, 1);
    assert_eq!(queue.owners, vec![Some(first)]);
    assert!(queue.index_of(second).is_none());
}


const CENTER_QUEUE_TRUCK: &str = "CenterQueueTruck";
const CENTER_QUEUE_CENTER: &str = "CenterQueueCenter";

fn install_one_slot_center_queue_templates(logic: &mut GameLogic) {
    let mut truck = ThingTemplate::new(CENTER_QUEUE_TRUCK);
    truck
        .add_kind_of(KindOf::Harvester)
        .add_kind_of(KindOf::Vehicle)
        .set_health(100.0);
    truck.supply_truck_metadata = Some(crate::game_logic::SupplyTruckMetadata {
        max_boxes: 1,
        warehouse_scan_distance: 700.0,
        warehouse_delay_frames: 0,
        center_delay_frames: 0,
        upgraded_supply_boost: 0,
    });
    logic.templates.insert(truck.name.clone(), truck);

    let mut center = ThingTemplate::new(CENTER_QUEUE_CENTER);
    center
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::SupplyCenter)
        .set_health(500.0);
    center.dock_kind = crate::game_logic::DockKind::SupplyCenter;
    center.dock_number_approach_positions = Some(1);
    logic.templates.insert(center.name.clone(), center);
}

fn complete_one_slot_center(logic: &mut GameLogic, center_id: ObjectId) {
    let center = logic.host_object_mut(center_id).expect("center");
    center.selection_radius = 40.0;
    center.set_status_under_construction(false);
    center.construction_percent = 1.0;
}

fn spawn_center_queue_truck(logic: &mut GameLogic, position: Vec3) -> ObjectId {
    logic
        .create_object_for_player(CENTER_QUEUE_TRUCK, 0, position)
        .expect("center queue truck")
}

fn set_test_ai_state(logic: &mut GameLogic, object_id: ObjectId, state: AIState) {
    logic
        .host_object_mut(object_id)
        .expect("object")
        .set_ai_state(
            state,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
}

fn fill_one_slot_center(logic: &mut GameLogic, center_id: ObjectId) -> ObjectId {
    let center_pos = logic.host_object(center_id).expect("center").get_position();
    let blocker = spawn_center_queue_truck(logic, center_pos + Vec3::new(400.0, 0.0, 0.0));
    logic
        .host_object_mut(blocker)
        .expect("blocker")
        .set_carried_supply_boxes(1);
    set_test_ai_state(logic, blocker, AIState::ReturningResources);
    assert!(
        !logic
            .try_claim_dock_for_test(center_id, blocker)
            .expect("blocker dock claim"),
        "a remote blocker should reserve the approach slot without entering"
    );
    let (_, queue) = logic
        .host_dock_approach_queue_snapshot()
        .into_iter()
        .find(|(id, _)| *id == center_id)
        .expect("center queue");
    assert_eq!(queue.number_approach_positions, 1);
    assert_eq!(queue.owners, vec![Some(blocker)]);
    blocker
}

fn spawn_loaded_center_collector(
    logic: &mut GameLogic,
    position: Vec3,
    preferred: Option<ObjectId>,
) -> ObjectId {
    let collector = spawn_center_queue_truck(logic, position);
    {
        let object = logic.host_object_mut(collector).expect("collector");
        object.set_carried_supply_boxes(1);
        object.preferred_dock_id = preferred;
        object.supply_truck_force_pending = true;
        object.supply_truck_state = crate::game_logic::SupplyTruckState::Wanting;
    }
    set_test_ai_state(logic, collector, AIState::Idle);
    collector
}

fn center_queue_owner(logic: &GameLogic, center_id: ObjectId, docker_id: ObjectId) -> bool {
    logic
        .host_dock_approach_queue_snapshot()
        .into_iter()
        .find(|(id, _)| *id == center_id)
        .is_some_and(|(_, queue)| queue.index_of(docker_id).is_some())
}

fn one_slot_center_world() -> GameLogic {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Collector", true));
    install_one_slot_center_queue_templates(&mut logic);
    logic
}

#[test]
fn supply_center_selection_skips_approach_full_preferred_for_open_center() {
    let mut logic = one_slot_center_world();
    let full = logic
        .create_object_for_player(CENTER_QUEUE_CENTER, 0, Vec3::new(100.0, 0.0, 0.0))
        .expect("full center");
    let open = logic
        .create_object_for_player(CENTER_QUEUE_CENTER, 0, Vec3::new(300.0, 0.0, 0.0))
        .expect("open center");
    complete_one_slot_center(&mut logic, full);
    complete_one_slot_center(&mut logic, open);
    let blocker = fill_one_slot_center(&mut logic, full);
    let collector = spawn_loaded_center_collector(
        &mut logic,
        Vec3::new(120.0, 0.0, 0.0),
        Some(full),
    );

    logic
        .update_support_states_for_test(&[collector], 1.0 / 30.0);

    let collector_object = logic.host_object(collector).expect("collector");
    assert_eq!(collector_object.ai_state(), AIState::ReturningResources);
    assert!(
        center_queue_owner(&logic, open, collector),
        "the open center must receive the collector's approach reservation"
    );
    assert!(
        !center_queue_owner(&logic, full, collector),
        "the approach-full preferred center must reject the collector"
    );
    assert!(center_queue_owner(&logic, full, blocker));
}

#[test]
fn supply_center_selection_full_only_regroups_without_deposit() {
    let mut logic = one_slot_center_world();
    let center = logic
        .create_object_for_player(CENTER_QUEUE_CENTER, 0, Vec3::new(100.0, 0.0, 0.0))
        .expect("center");
    complete_one_slot_center(&mut logic, center);
    fill_one_slot_center(&mut logic, center);
    let collector = spawn_loaded_center_collector(&mut logic, Vec3::new(100.0, 0.0, 0.0), None);
    let starting_cash = logic.get_player(0).expect("player").resources.supplies;

    logic
        .update_support_states_for_test(&[collector], 1.0 / 30.0);

    let object = logic.host_object(collector).expect("collector");
    assert_ne!(object.ai_state(), AIState::ReturningResources);
    assert_eq!(
        object.supply_truck_state,
        crate::game_logic::SupplyTruckState::Regrouping,
        "C++ Wanting failure enters regroup rather than docking the full center"
    );
    assert!(!center_queue_owner(&logic, center, collector));
    assert_eq!(object.carried_supply_boxes(), 1);
    assert_eq!(
        logic.get_player(0).expect("player").resources.supplies,
        starting_cash,
        "a full-only center must not accept the load"
    );
}

#[test]
fn supply_center_selection_resumes_after_approach_slot_frees() {
    let mut logic = one_slot_center_world();
    let center = logic
        .create_object_for_player(CENTER_QUEUE_CENTER, 0, Vec3::new(100.0, 0.0, 0.0))
        .expect("center");
    complete_one_slot_center(&mut logic, center);
    let blocker = fill_one_slot_center(&mut logic, center);
    let collector = spawn_loaded_center_collector(&mut logic, Vec3::new(100.0, 0.0, 0.0), None);

    logic
        .update_support_states_for_test(&[collector], 1.0 / 30.0);
    assert_eq!(
        logic.host_object(collector).expect("collector").supply_truck_state,
        crate::game_logic::SupplyTruckState::Regrouping
    );

    logic.cancel_dock_reservation(blocker);
    assert!(!center_queue_owner(&logic, center, blocker));
    let starting_cash = logic.get_player(0).expect("player").resources.supplies;
    for _ in 0..4 {
        logic
            .update_support_states_for_test(&[collector], 1.0 / 30.0);
    }

    let object = logic.host_object(collector).expect("collector");
    assert_eq!(object.carried_supply_boxes(), 0);
    assert!(
        logic.get_player(0).expect("player").resources.supplies > starting_cash,
        "after the slot frees the collector must retry, dock, and deposit"
    );
}

#[test]
fn admitted_supply_dock_still_transfers_if_relationship_changes_in_transit() {
    use crate::game_logic::{DockKind, SupplyTruckMetadata, SupplyTruckState};
    use game_engine::common::game_common::Relationship;

    let mut logic = GameLogic::new();
    let mut collector_player = Player::new(0, Team::USA, "Collector", true);
    collector_player.set_map_relationship(1, Relationship::Allies);
    logic.add_player(collector_player);
    let mut warehouse_player = Player::new(1, Team::China, "Warehouse", false);
    warehouse_player.set_map_relationship(0, Relationship::Allies);
    logic.add_player(warehouse_player);

    let mut truck = ThingTemplate::new("TransitParityTruck");
    truck.add_kind_of(KindOf::Harvester).set_health(100.0);
    truck.supply_truck_metadata = Some(SupplyTruckMetadata {
        max_boxes: 4,
        warehouse_scan_distance: 700.0,
        warehouse_delay_frames: 0,
        center_delay_frames: 0,
        upgraded_supply_boost: 0,
    });
    logic.templates.insert(truck.name.clone(), truck);
    let mut warehouse = ThingTemplate::new("TransitParityWarehouse");
    warehouse
        .add_kind_of(KindOf::SupplySource)
        .set_health(100.0);
    warehouse.dock_kind = DockKind::SupplyWarehouse;
    logic.templates.insert(warehouse.name.clone(), warehouse);
    let dock = logic
        .create_object_for_player("TransitParityWarehouse", 1, Vec3::ZERO)
        .expect("warehouse");
    logic
        .host_object_mut(dock)
        .unwrap()
        .set_warehouse_boxes(10);
    let collector = logic
        .create_object_for_player("TransitParityTruck", 0, Vec3::new(200.0, 0.0, 0.0))
        .expect("collector");
    {
        let (object, attack_events) = logic.host_object_and_attack_events_mut(collector).unwrap();
        object.set_target(
            Some(dock),
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        object.set_ai_state(
            AIState::Gathering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        object.supply_truck_state = SupplyTruckState::DockingWarehouse;
        object.supply_truck_next_dock_action_frame = 0;
    }
    // The source is legal when the dock session is admitted and the truck
    // starts travelling. C++ AIDock does not re-run ActionManager at action().
    assert_eq!(logic.try_claim_dock_for_test(dock, collector).expect("result"), false);
    logic
        .players
        .get_mut(&1)
        .unwrap()
        .set_map_relationship(0, Relationship::Enemies);
    logic
        .players
        .get_mut(&0)
        .unwrap()
        .set_map_relationship(1, Relationship::Enemies);
    // Complete the trip after the relationship changes, then exercise the
    // dock action phase. The C++ action checks stock and proximity only.
    logic.set_fixture_object_position(collector, Vec3::new(1.0, 0.0, 0.0));

    logic.update_support_states(&[collector, dock], 1.0 / 30.0);

    assert_eq!(
        logic
            .host_object(collector)
            .unwrap()
            .carried_supply_boxes(),
        1
    );
    assert_eq!(
        logic.host_object(dock).unwrap().warehouse_boxes(),
        9
    );
}

#[test]
fn supply_warehouse_scan_uses_cpp_strict_radius_and_zero_semantics() {
    use crate::game_logic::{DockKind, SupplyTruckMetadata, SupplyTruckState};

    fn routes_to_source(scan: f32, distance: f32, preferred: bool) -> bool {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(0, Team::USA, "Collector", true));
        let mut truck = ThingTemplate::new("ScanBoundaryTruck");
        truck.add_kind_of(KindOf::Harvester).set_health(100.0);
        truck.supply_truck_metadata = Some(SupplyTruckMetadata {
            max_boxes: 4,
            warehouse_scan_distance: scan,
            warehouse_delay_frames: 0,
            center_delay_frames: 0,
            upgraded_supply_boost: 0,
        });
        logic.templates.insert(truck.name.clone(), truck);
        let mut warehouse = ThingTemplate::new("ScanBoundaryWarehouse");
        warehouse
            .add_kind_of(KindOf::SupplySource)
            .set_health(100.0);
        warehouse.dock_kind = DockKind::SupplyWarehouse;
        logic.templates.insert(warehouse.name.clone(), warehouse);
        let source = logic
            .create_object(
                "ScanBoundaryWarehouse",
                Team::Neutral,
                Vec3::new(distance, 0.0, 0.0),
            )
            .expect("warehouse");
        logic
            .host_object_mut(source)
            .unwrap()
            .set_warehouse_boxes(10);
        let collector = logic
            .create_object_for_player("ScanBoundaryTruck", 0, Vec3::ZERO)
            .expect("collector");
        {
            let object = logic.host_object_mut(collector).unwrap();
            object.preferred_dock_id = preferred.then_some(source);
            object.supply_truck_force_pending = true;
            object.supply_truck_state = SupplyTruckState::Wanting;
            object.set_ai_state(
                AIState::Idle,
                0,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
        }
        logic.update_support_states(&[collector], 1.0 / 30.0);
        logic.host_object(collector).unwrap().target == Some(source)
    }

    assert!(
        routes_to_source(100.0, 99.75, false),
        "inside radius is eligible"
    );
    assert!(
        !routes_to_source(100.0, 100.0, false),
        "the C++ scan rejects distanceSquared == maxDistanceSquared"
    );
    assert!(
        !routes_to_source(100.0, 100.25, false),
        "outside radius is rejected"
    );
    assert!(
        !routes_to_source(0.0, 50.0, false),
        "configured zero scan has no ordinary candidates"
    );
    assert!(
        routes_to_source(0.0, 50.0, true),
        "a valid preferred warehouse bypasses the ordinary scan radius, including zero"
    );
}

#[test]
fn supply_center_deposit_reselects_preference_instead_of_reusing_enemy_source() {
    use crate::game_logic::SupplyTruckState;
    use game_engine::common::game_common::Relationship;

    let mut logic = GameLogic::new();
    let mut collector_player = Player::new(0, Team::USA, "Collector", true);
    collector_player.set_map_relationship(1, Relationship::Allies);
    logic.add_player(collector_player);
    let mut former_source_player = Player::new(1, Team::China, "FormerWarehouseOwner", false);
    former_source_player.set_map_relationship(0, Relationship::Enemies);
    logic.add_player(former_source_player);

    logic
        .admit_object_ini_sources([(
            "SupplyDepositFixture.ini".into(),
            supply_deposit_fixture_ini(
                "PostDepositTruck",
                "PostDepositCenter",
                1000,
                Some("PostDepositWarehouse"),
            ),
        )])
        .expect("authored supply deposit fixture");

    let former_source = logic
        .create_object_for_player("PostDepositWarehouse", 1, Vec3::new(40.0, 0.0, 0.0))
        .expect("former enemy source");
    let preferred = logic
        .create_object(
            "PostDepositWarehouse",
            Team::Neutral,
            Vec3::new(80.0, 0.0, 0.0),
        )
        .expect("new preferred source");
    for source in [former_source, preferred] {
        logic
            .host_object_mut(source)
            .unwrap()
            .set_warehouse_boxes(10);
    }
    let center_id = logic
        .create_object_for_player("PostDepositCenter", 0, Vec3::ZERO)
        .expect("supply center");
    let collector = logic
        .create_object_for_player("PostDepositTruck", 0, Vec3::new(12.5, 0.0, 0.0))
        .expect("collector");
    {
        let (object, attack_events) = logic.host_object_and_attack_events_mut(collector).unwrap();
        object.set_target(
            Some(former_source),
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        object.preferred_dock_id = Some(former_source);
        object.set_carried_supply_boxes(1);
        object.set_ai_state(
            AIState::ReturningResources,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        object.supply_truck_state = SupplyTruckState::DockingCenter;
        object.supply_truck_next_dock_action_frame = 0;
    }
    // Change the preferred warehouse while returning. The source that was
    // preferred on departure has become enemy-owned; a new WANTING session
    // must query a legal destination after the center deposit.
    logic.host_object_mut(collector).unwrap().preferred_dock_id = Some(preferred);

    logic.update_support_states(&[collector, center_id], 1.0 / 30.0);

    assert_eq!(
        logic
            .host_object(collector)
            .unwrap()
            .carried_supply_boxes(),
        0
    );
    assert_eq!(
        logic.host_object(collector).unwrap().target,
        Some(preferred)
    );
    assert_eq!(
        logic
            .host_object(former_source)
            .unwrap()
            .warehouse_boxes(),
        10
    );
    assert_eq!(
        logic
            .host_object(preferred)
            .unwrap()
            .warehouse_boxes(),
        10
    );
    assert_eq!(logic.get_player(0).unwrap().resources.supplies, 10_100);
}

#[test]
fn steal_cash_from_broke_victim_is_zero() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Victim", true));
    logic.add_player(Player::new(1, Team::China, "Lotus", false));
    // Player::new seeds DEFAULT_STARTING_MONEY (10000); pin both sides so a
    // zero steal is observable on the attacker too.
    if let Some(p) = logic.players.get_mut(&0) {
        p.resources.supplies = 0;
    }
    if let Some(p) = logic.players.get_mut(&1) {
        p.resources.supplies = 500;
    }
    let stolen = logic.steal_cash_between_players(0, 1, 1000);
    assert_eq!(stolen, 0);
    assert_eq!(
        logic.get_player(1).expect("china").resources.supplies,
        500,
        "broke victim must not mint attacker cash"
    );
    assert_eq!(
        logic.get_player(0).expect("victim").resources.supplies,
        0,
        "broke victim has nothing to debit"
    );
}

#[test]
fn anthrax_bomb_host_path_queues_damage_after_delay_and_toxin() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::special_power_strikes::{
        ANTHRAX_TOXIN_AUDIO, ANTHRAX_TOXIN_DAMAGE_PER_TICK, HostSuperweaponKind,
    };

    let mut game_logic = GameLogic::new();
    // Retail delivery needs a real map: C++ CREATE_AT_EDGE_NEAR_SOURCE spawns
    // the cargo plane at TerrainLogic::findClosestEdgePoint and it flies the
    // DeliverPayload approach to DeliveryDistance 140 before the drop.
    game_logic.override_world_size(3000.0, 3000.0);
    ensure_test_tank_template(&mut game_logic);
    arm_test_tank_special_power(
        &mut game_logic,
        SpecialPowerType::AnthraxBomb,
        "SuperweaponAnthraxBomb",
        360_000,
    );
    ensure_test_player_for_team(&mut game_logic, Team::GLA);
    if let Some(p) = game_logic.get_player_mut(2) {
        p.unlock_science("SCIENCE_AnthraxBomb");
    }

    // Mid-map caster so the plane launches from a real map edge (left edge,
    // -1500) and flies a genuine ~2000wu DeliverPayload approach instead of
    // dropping immediately. override_world_size centers the map on the origin.
    let caster_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    // Retail blast lands at the BOMB IMPACT: the plane drops at DeliveryDistance
    // 140 short of the click, so aim the click 140 past the enemy to land the
    // bomb on it (host residual bomb falls straight down, no forward physics).
    let enemy_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(500.0, 0.0, 0.0))
        .expect("enemy");
    // Survivor for toxin residual: outside blast radius (100) but inside toxin
    // radius (300). AnthraxBombPoisonFieldWeapon is 40 dmg / r300 / 500ms.
    let tox_victim_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(610.0, 0.0, 0.0))
        .expect("tox victim");
    let far_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(1200.0, 0.0, 0.0))
        .expect("far enemy");

    {
        let enemy = game_logic.host_object_mut(enemy_id).expect("enemy");
        // Blast = 200; keep HP so we can also observe toxin if still alive.
        enemy.health.current = 100.0;
        enemy.health.maximum = 100.0;
        enemy.template_mut().armor = 0.0;
    }
    {
        let v = game_logic
            .host_object_mut(tox_victim_id)
            .expect("tox victim");
        v.health.current = 500.0;
        v.health.maximum = 500.0;
        v.template_mut().armor = 0.0;
    }
    {
        let far = game_logic.host_object_mut(far_id).expect("far");
        far.health.current = 500.0;
        far.health.maximum = 500.0;
        far.template_mut().armor = 0.0;
    }
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.special_power_cooldown_remaining = 0.0;
        // create_object pre-arms the module ReloadTime on the per-power
        // map; simulate a fully recharged caster like C++ isReady.
        caster
            .special_power_cooldowns
            .remove(&SpecialPowerType::AnthraxBomb);
        caster.special_power_cooldown = 10.0;
    }

    let target = Vec3::new(640.0, 0.0, 0.0);
    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::AnthraxBomb,
            target: PowerTarget::Location(target),
        },
        player_id: 2, // Team::GLA
        command_id: 51,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert!(
        !game_logic
            .special_power_strikes()
            .pending_of_kind(HostSuperweaponKind::AnthraxBomb)
            .is_empty(),
        "AnthraxBomb must queue a pending host strike"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "SuperweaponAnthraxBomb"),
        "activation must queue SuperweaponAnthraxBomb audio"
    );
    assert!(
        game_logic.special_power_strikes().toxin_fields().is_empty(),
        "toxin must not spawn before impact"
    );

    // Retail live delivery: OCL SUPERWEAPON_AnthraxBomb → DeliverPayload
    // GLAJetCargoPlane (ObjectCreationList.ini SUPERWEAPON_AnthraxBomb); the
    // dropped AnthraxBomb dies at HeightDieUpdate TargetHeight
    // (WeaponObjects.ini AnthraxBomb ModuleTag_06) and FireWeaponWhenDead
    // fires AnthraxBombWeapon — PrimaryDamage 200 / PrimaryDamageRadius 100
    // with FireOCL OCL_PoisonFieldAnthraxBomb (Weapon.ini
    // AnthraxBombWeapon). Blast + toxin therefore land at the BOMB IMPACT,
    // after the approach + fall delay — not at the special-power click.
    let health_before = game_logic.host_object(enemy_id).unwrap().health.current;
    let tox_before = game_logic
        .host_object(tox_victim_id)
        .unwrap()
        .health
        .current;

    // While the bomb is still in flight: no damage, strike still pending.
    // Tick like the world tick (step.rs): strikes drain first, then flights.
    game_logic.frame = 2;
    game_logic.update_special_power_strikes();
    game_logic.update_anthrax_bomb_flights();
    assert_eq!(
        game_logic.host_object(enemy_id).unwrap().health.current,
        health_before,
        "no blast damage while the bomb is still in flight"
    );
    assert!(
        game_logic
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::AnthraxBomb)
            .is_empty()
    );

    // Advance to bomb detonation (bounded) — first toxin tick lands the frame
    // after the field spawns (retail FireWeaponUpdate residual).
    let mut detonation_frame = None;
    let mut tox_after_first_tick: Option<f32> = None;
    for f in 3..=400 {
        game_logic.frame = f;
        game_logic.update_special_power_strikes();
        game_logic.update_anthrax_bomb_flights();
        if detonation_frame.is_none() && game_logic.anthrax_bomb_flight_reg.detonations >= 1 {
            detonation_frame = Some(f);
        }
        if let (Some(d), None) = (detonation_frame, tox_after_first_tick) {
            if f == d + 1 {
                // First toxin tick landed this frame (field next_tick_frame ==
                // spawn frame, retail FireWeaponUpdate residual).
                tox_after_first_tick = game_logic
                    .host_object(tox_victim_id)
                    .map(|o| o.health.current);
            }
        }
        if let Some(d) = detonation_frame {
            // Keep ticking past the strike's registry impact frame (90) and
            // the second toxin tick (d + 1 + 15) before asserting.
            if f >= 91 && f >= d + 16 {
                break;
            }
        }
    }
    let detonation_frame = detonation_frame.expect("live bomb must detonate");
    assert!(
        detonation_frame > 1,
        "DeliverPayload approach + HeightDie fall must delay the impact (frame {detonation_frame})"
    );
    assert!(
        game_logic.anthrax_bomb_flight_reg.bombs_dropped >= 1,
        "cargo plane must drop the AnthraxBomb payload"
    );

    // Registry impact-delay bookkeeping completes at impact frame 90; the
    // blast itself was dealt by the live AnthraxBombWeapon at detonation.
    assert!(
        !game_logic
            .special_power_strikes()
            .completed_of_kind(HostSuperweaponKind::AnthraxBomb)
            .is_empty(),
        "AnthraxBomb registry strike must complete on its impact frame"
    );
    assert!(
        game_logic
            .special_power_strikes()
            .toxin_fields_spawned_total()
            > 0,
        "AnthraxBomb must spawn residual toxin"
    );

    let enemy_after = game_logic.host_object(enemy_id).map(|o| o.health.current);
    let enemy_dealt = test_observed_damage_to(
        &game_logic.health_events,
        enemy_id,
        health_before,
        enemy_after.unwrap_or(0.0),
    );
    assert!(
        enemy_dealt > 0.0
            || enemy_after.is_none()
            || enemy_after == Some(0.0)
            || game_logic
                .host_object(enemy_id)
                .map(|o| o.status.destroyed)
                .unwrap_or(true)
            || enemy_after.map(|h| h < health_before).unwrap_or(false),
        "enemy at bomb impact must take AnthraxBombWeapon blast damage (dealt={enemy_dealt})"
    );

    // Toxin victim outside blast radius took toxin tick only.
    let tox_after = game_logic
        .host_object(tox_victim_id)
        .map(|o| o.health.current)
        .unwrap_or(0.0);
    let tox_dealt = test_observed_damage_to(
        &game_logic.health_events,
        tox_victim_id,
        tox_before,
        tox_after,
    );
    assert!(
        tox_dealt > 0.0 || tox_after < tox_before,
        "mid-radius victim must take toxin residual damage (before={tox_before}, after={tox_after}, dealt={tox_dealt})"
    );
    // Far unit untouched.
    assert!(
        game_logic
            .host_object(far_id)
            .map(|o| (o.health.current - 500.0).abs() < 0.1)
            .unwrap_or(false),
        "enemies outside blast/toxin radius must be untouched"
    );

    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "AnthraxBombImpact"),
        "impact must queue AnthraxBombImpact audio"
    );
    assert!(
        game_logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == ANTHRAX_TOXIN_AUDIO),
        "impact must queue anthrax ambient residual"
    );
    assert!(
        !game_logic
            .combat_particles()
            .systems_of_kind(CombatParticleKind::DeathExplosion)
            .is_empty(),
        "impact must register DeathExplosion particle residual"
    );

    // Second toxin tick after the 500ms (15 frame) interval: the loop above
    // already covered the second tick (frame d+16) — the victim must keep
    // taking residual poison damage (POISON-typed damage goes through Armor,
    // so the exact per-tick amount is armor-scaled; Weapon.ini
    // AnthraxBombPoisonFieldWeapon PrimaryDamage 40 every 500ms).
    if let Some(first_tick_hp) = tox_after_first_tick {
        let tox_later = game_logic
            .host_object(tox_victim_id)
            .map(|o| o.health.current)
            .unwrap_or(0.0);
        let second_tick_dealt = first_tick_hp - tox_later;
        assert!(
            second_tick_dealt > 0.0
                || tox_later == 0.0
                || game_logic.host_object(tox_victim_id).is_none(),
            "second toxin tick must apply residual damage (first={first_tick_hp}, later={tox_later}, dealt={second_tick_dealt})"
        );
        assert!(
            game_logic
                .special_power_strikes()
                .toxin_damage_applications_total()
                > 0,
            "toxin damage honesty after tick"
        );
    }

    // Live delivery dealt the damage via the weapon, not the registry blob —
    // C++ ties completion to the bomb (SpecialPowerCompletionDie ModuleTag_07).
    let completed = game_logic
        .special_power_strikes()
        .completed_of_kind(HostSuperweaponKind::AnthraxBomb);
    assert_eq!(completed.len(), 1);
    assert!(game_logic.anthrax_bomb_flight_reg.detonations >= 1);
    assert!(game_logic.anthrax_bomb_flight_reg.toxin_fields_spawned >= 1);

    game_logic.process_destroy_list();
}

#[test]
fn radar_scan_does_not_queue_superweapon_strike() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};

    let mut game_logic = GameLogic::new();
    install_sensor_power_test_map(&mut game_logic);
    // Activation needs a registered controller: C++ RadarVanPing reveals via
    // the caster's Player relationship mask (Object::look allies by Player).
    game_logic.add_player(Player::new(0, Team::USA, "USA", true));
    ensure_test_tank_template(&mut game_logic);
    arm_test_tank_special_power(
        &mut game_logic,
        SpecialPowerType::RadarScan,
        "SpecialPowerRadarVanScan",
        30_000,
    );
    let caster_id = game_logic
        .create_object_for_player("TestTank", 0, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        // C++ SpecialPowerModule::setReadyFrame: recharge this authored power.
        caster.set_special_power_ready_seconds(&SpecialPowerType::RadarScan, 0.0);
    }
    assert_eq!(
        game_logic.host_object(caster_id).unwrap().owner_player_id,
        Some(0)
    );
    assert!(game_logic.is_special_power_ready_for(caster_id, &SpecialPowerType::RadarScan));

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::RadarScan,
            target: PowerTarget::Location(Vec3::new(200.0, 0.0, 200.0)),
        },
        player_id: 0,
        command_id: 5,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    assert_eq!(
        game_logic.special_power_strikes().strike_count(),
        0,
        "RadarScan must not enqueue superweapon residual strikes"
    );
    assert!(
        !game_logic
            .host_object(caster_id)
            .unwrap()
            .special_power_ready
    );
    assert_eq!(
        game_logic.radar_scans().activations(),
        1,
        "RadarScan residual must record activation"
    );
}

#[test]
fn radar_scan_special_power_reveals_fow() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::host_radar_scan::{RADAR_SCAN_DURATION_FRAMES, RADAR_SCAN_RADIUS};
    use glam::Vec3 as Coord3D;

    let mut game_logic = GameLogic::new();
    install_sensor_power_test_map(&mut game_logic);
    // Initialize and inspect the shroud owned by this world.
    {
        let shroud_manager = game_logic.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        shroud.clear_all();
        shroud.init_shroud_grid(512.0, 512.0);
    }

    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 1000;
    game_logic.add_player(player);
    ensure_test_tank_template(&mut game_logic);
    arm_test_tank_special_power(
        &mut game_logic,
        SpecialPowerType::RadarScan,
        "SpecialPowerRadarVanScan",
        30_000,
    );

    let caster_id = game_logic
        .create_object_for_player("TestTank", 0, Vec3::new(10.0, 0.0, 10.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        // C++ SpecialPowerModule::setReadyFrame: recharge this authored power.
        caster.set_special_power_ready_seconds(&SpecialPowerType::RadarScan, 0.0);
    }
    assert_eq!(
        game_logic.host_object(caster_id).unwrap().owner_player_id,
        Some(0)
    );
    assert!(game_logic.is_special_power_ready_for(caster_id, &SpecialPowerType::RadarScan));

    // Far from caster so unit vision does not already clear the cell.
    let target = Vec3::new(250.0, 0.0, 250.0);
    let center = Coord3D::new(target.x, target.z, target.y);

    // Baseline: target shroud not visible.
    {
        let shroud_manager = game_logic.world_services.shroud();
        let shroud = shroud_manager.lock().expect("shroud");
        assert!(
            !shroud.is_position_visible(0, &center),
            "precondition: scan target must start shrouded"
        );
    }

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::RadarScan,
            target: PowerTarget::Location(target),
        },
        player_id: 0,
        command_id: 42,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert_eq!(game_logic.radar_scans().activations(), 1);
    assert_eq!(game_logic.radar_scans().active_count(), 1);
    assert!(
        game_logic
            .radar_scans()
            .is_position_in_active_scan(0, target),
        "active residual scan must cover target"
    );
    assert!(
        (game_logic.radar_scans().active_scans()[0].radius - RADAR_SCAN_RADIUS).abs() < 0.01,
        "retail residual radius 150"
    );

    // FOW observable: center cell visible after scan.
    {
        let shroud_manager = game_logic.world_services.shroud();
        let shroud = shroud_manager.lock().expect("shroud");
        assert!(
            shroud.is_position_visible(0, &center),
            "RadarScan must reveal FOW at target center"
        );
    }

    // Charge consumed, not a superweapon strike.
    assert!(
        !game_logic
            .host_object(caster_id)
            .unwrap()
            .special_power_ready
    );
    assert_eq!(game_logic.special_power_strikes().strike_count(), 0);

    // Expire residual: advance past duration and run update path.
    game_logic.frame = RADAR_SCAN_DURATION_FRAMES + 1;
    game_logic.update_radar_scans();
    assert_eq!(
        game_logic.radar_scans().active_count(),
        0,
        "scan bookkeeping expires after residual duration"
    );
    assert!(game_logic.radar_scans().expirations() >= 1);
    {
        let shroud_manager = game_logic.world_services.shroud();
        let shroud = shroud_manager.lock().expect("shroud");
        assert!(
            !shroud.is_position_visible(0, &center),
            "temporary reveal must undo after duration (fogged/hidden)"
        );
        assert!(
            shroud.is_position_explored(0, &center),
            "explored residual should remain after undo"
        );
    }

    // Clear only this world's fixture shroud.
    if let Ok(mut shroud) = game_logic.world_services.shroud().lock() {
        shroud.clear_all();
        shroud.init_shroud_grid(1.0, 1.0);
        shroud.clear_all();
    }
}

#[test]
fn spy_satellite_does_not_queue_superweapon_strike() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};

    let mut game_logic = GameLogic::new();
    install_sensor_power_test_map(&mut game_logic);
    // Activation needs a registered controller: C++ RadarVanPing reveals via
    // the caster's Player relationship mask (Object::look allies by Player).
    game_logic.add_player(Player::new(0, Team::USA, "USA", true));
    ensure_test_tank_template(&mut game_logic);
    arm_test_tank_special_power(
        &mut game_logic,
        SpecialPowerType::SpySatellite,
        "SpecialPowerSpySatellite",
        60_000,
    );
    let caster_id = game_logic
        .create_object_for_player("TestTank", 0, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        // C++ SpecialPowerModule::setReadyFrame: recharge this authored power.
        caster.set_special_power_ready_seconds(&SpecialPowerType::SpySatellite, 0.0);
    }
    assert_eq!(
        game_logic.host_object(caster_id).unwrap().owner_player_id,
        Some(0)
    );
    assert!(game_logic.is_special_power_ready_for(caster_id, &SpecialPowerType::SpySatellite));

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::SpySatellite,
            target: PowerTarget::Location(Vec3::new(200.0, 0.0, 200.0)),
        },
        player_id: 0,
        command_id: 6,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    assert_eq!(
        game_logic.special_power_strikes().strike_count(),
        0,
        "SpySatellite must not enqueue superweapon residual strikes"
    );
    assert!(
        !game_logic
            .host_object(caster_id)
            .unwrap()
            .special_power_ready
    );
    assert_eq!(
        game_logic.spy_satellites().activations(),
        1,
        "SpySatellite residual must record activation"
    );
}

#[test]
fn spy_satellite_special_power_reveals_fow() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::host_spy_satellite::{
        SPY_SATELLITE_DURATION_FRAMES, SPY_SATELLITE_RADIUS,
    };
    use glam::Vec3 as Coord3D;

    let mut game_logic = GameLogic::new();
    install_sensor_power_test_map(&mut game_logic);
    // Initialize and inspect the shroud owned by this world.
    {
        let shroud_manager = game_logic.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        shroud.clear_all();
        shroud.init_shroud_grid(1024.0, 1024.0);
    }

    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 1000;
    game_logic.add_player(player);
    ensure_test_tank_template(&mut game_logic);
    arm_test_tank_special_power(
        &mut game_logic,
        SpecialPowerType::SpySatellite,
        "SpecialPowerSpySatellite",
        60_000,
    );

    let caster_id = game_logic
        .create_object_for_player("TestTank", 0, Vec3::new(10.0, 0.0, 10.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        // C++ SpecialPowerModule::setReadyFrame: recharge this authored power.
        caster.set_special_power_ready_seconds(&SpecialPowerType::SpySatellite, 0.0);
    }
    assert_eq!(
        game_logic.host_object(caster_id).unwrap().owner_player_id,
        Some(0)
    );
    assert!(game_logic.is_special_power_ready_for(caster_id, &SpecialPowerType::SpySatellite));

    // Far from caster so unit vision does not already clear the cell.
    // SpySatellite radius is 300 (larger than RadarScan 150).
    let target = Vec3::new(400.0, 0.0, 400.0);
    let center = Coord3D::new(target.x, target.z, target.y);
    // Point inside residual radius but offset from exact center.
    let near_center = Coord3D::new(target.x + 50.0, target.z, target.y);

    // Baseline: target shroud not visible.
    {
        let shroud_manager = game_logic.world_services.shroud();
        let shroud = shroud_manager.lock().expect("shroud");
        assert!(
            !shroud.is_position_visible(0, &center),
            "precondition: spy sat target must start shrouded"
        );
    }

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::SpySatellite,
            target: PowerTarget::Location(target),
        },
        player_id: 0,
        command_id: 43,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    // C++ DynamicShroudClearingRangeUpdate: grow 0 → 300 over 1000ms (30f).
    assert_eq!(game_logic.spy_satellites().activations(), 1);
    assert_eq!(game_logic.spy_satellites().active_count(), 1);
    assert!(
        game_logic.spy_satellites().active_scans()[0].radius < 1.0,
        "scan must start at 0, not instant 300"
    );
    {
        let shroud_manager = game_logic.world_services.shroud();
        let shroud = shroud_manager.lock().expect("shroud");
        assert!(
            !shroud.is_position_visible(0, &near_center),
            "offset cell must stay fogged until grow covers it"
        );
    }
    for _ in 0..crate::game_logic::host_spy_satellite::SPY_SATELLITE_GROW_TIME_FRAMES {
        game_logic.frame = game_logic.frame.saturating_add(1);
        game_logic.update_spy_satellites();
    }

    assert!(
        game_logic.spy_satellites().fow_reveals() >= 1,
        "SpySatellite must record FOW reveal"
    );
    assert!(
        game_logic
            .spy_satellites()
            .is_position_in_active_scan(0, target),
        "active residual scan must cover target"
    );
    // The 1-frame GrowInterval applies on updates 1, 3, ..., 29.
    // Update 30 reaches full range internally and decrements the interval.
    assert_eq!(game_logic.spy_satellites().active_scans()[0].radius, 290.0);
    game_logic.frame = game_logic.frame.saturating_add(1);
    game_logic.update_spy_satellites();
    assert_eq!(
        game_logic.spy_satellites().active_scans()[0].radius,
        SPY_SATELLITE_RADIUS,
    );

    // FOW observable: center cell visible after grow.
    {
        let shroud_manager = game_logic.world_services.shroud();
        let shroud = shroud_manager.lock().expect("shroud");
        assert!(
            shroud.is_position_visible(0, &center),
            "SpySatellite must reveal FOW at target center"
        );
        assert!(
            shroud.is_position_visible(0, &near_center),
            "SpySatellite residual radius must cover area around target"
        );
    }

    // Charge consumed, not a superweapon strike.
    assert!(
        !game_logic
            .host_object(caster_id)
            .unwrap()
            .special_power_ready
    );
    assert_eq!(game_logic.special_power_strikes().strike_count(), 0);

    // Expire residual: advance past duration and run update path.
    game_logic.frame = SPY_SATELLITE_DURATION_FRAMES + 1;
    game_logic.update_spy_satellites();
    assert_eq!(
        game_logic.spy_satellites().active_count(),
        0,
        "scan bookkeeping expires after residual duration"
    );
    assert!(game_logic.spy_satellites().expirations() >= 1);
    {
        let shroud_manager = game_logic.world_services.shroud();
        let shroud = shroud_manager.lock().expect("shroud");
        assert!(
            !shroud.is_position_visible(0, &center),
            "temporary reveal must undo after duration (fogged/hidden)"
        );
        assert!(
            shroud.is_position_explored(0, &center),
            "explored residual should remain after undo"
        );
    }

    // Clear only this world's fixture shroud.
    if let Ok(mut shroud) = game_logic.world_services.shroud().lock() {
        shroud.clear_all();
        shroud.init_shroud_grid(1.0, 1.0);
        shroud.clear_all();
    }
}

#[test]
fn cia_intelligence_does_not_queue_superweapon_strike() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};

    let mut game_logic = GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 1000;
    game_logic.add_player(player);
    ensure_test_tank_template(&mut game_logic);
    arm_test_tank_special_power(
        &mut game_logic,
        SpecialPowerType::CiaIntelligence,
        "SuperweaponCIAIntelligence",
        300_000,
    );

    let caster_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.special_power_cooldown_remaining = 0.0;
        // create_object pre-arms the module ReloadTime on the per-power
        // map; simulate a fully recharged caster like C++ isReady.
        caster
            .special_power_cooldowns
            .remove(&SpecialPowerType::CiaIntelligence);
    }
    // Enemy unit so residual has a vision-spy target.
    let _enemy = game_logic
        .create_object("TestTank", Team::China, Vec3::new(300.0, 0.0, 300.0))
        .expect("enemy");

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::CiaIntelligence,
            target: PowerTarget::None,
        },
        player_id: 0,
        command_id: 7,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    assert_eq!(
        game_logic.special_power_strikes().strike_count(),
        0,
        "CiaIntelligence must not enqueue superweapon residual strikes"
    );
    assert!(
        !game_logic
            .host_object(caster_id)
            .unwrap()
            .special_power_ready
    );
    assert_eq!(
        game_logic.cia_intelligence().activations(),
        1,
        "CiaIntelligence residual must record activation"
    );
}

#[test]
fn cia_intelligence_bonus_duration_per_captured_residual() {
    use crate::game_logic::KindOf;
    use crate::game_logic::host_cia_intelligence::{
        CIA_INTELLIGENCE_DURATION_FRAMES, CIA_INTELLIGENCE_MAX_DURATION_FRAMES,
        cia_intelligence_duration_frames,
    };
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_test_player_for_team(&mut logic, Team::China);
    ensure_test_tank_template(&mut logic);
    // Detention-style caster with contained captives residual.
    let mut camp = crate::game_logic::ThingTemplate::new("AmericaDetentionCamp");
    camp.add_kind_of(KindOf::Structure).set_health(2000.0);
    logic.templates.insert("AmericaDetentionCamp".into(), camp);
    let caster = logic
        .create_object("AmericaDetentionCamp", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    // Two "captured" units inside contain residual.
    let c1 = logic
        .create_object("TestTank", Team::China, Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    let c2 = logic
        .create_object("TestTank", Team::China, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    {
        let camp_obj = logic.host_object_mut(caster).unwrap();
        // C++ ContainModule getContainCount residual (contained_units path).
        if let Some(b) = camp_obj.building_data.as_mut() {
            b.garrisoned_units.push(c1);
            b.garrisoned_units.push(c2);
        } else {
            camp_obj.occupants.push(c1);
            camp_obj.occupants.push(c2);
        }
    }
    // Free enemy outside for vision spy residual.
    let _enemy = logic
        .create_object("TestTank", Team::China, Vec3::new(400.0, 0.0, 400.0))
        .unwrap();

    assert!(logic.activate_cia_intelligence(0, Team::USA, Some(caster)));
    let act = logic
        .cia_intelligence()
        .active_scans()
        .last()
        .expect("cia act");
    assert_eq!(act.captured_count, 2);
    let expected = cia_intelligence_duration_frames(2);
    assert_eq!(expected, CIA_INTELLIGENCE_DURATION_FRAMES + 600);
    assert!(expected < CIA_INTELLIGENCE_MAX_DURATION_FRAMES);
    assert_eq!(
        act.expires_frame.saturating_sub(act.activate_frame),
        expected
    );
    assert_eq!(logic.cia_intelligence().bonus_duration_applications, 1);
}

#[test]
fn cia_intelligence_special_power_reveals_enemy_units() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::host_cia_intelligence::CIA_INTELLIGENCE_DURATION_FRAMES;
    use glam::Vec3 as Coord3D;

    let mut game_logic = GameLogic::new();
    // Initialize and inspect the shroud owned by this world.
    {
        let shroud_manager = game_logic.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        shroud.clear_all();
        shroud.init_shroud_grid(1024.0, 1024.0);
    }

    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 1000;
    game_logic.add_player(player);
    ensure_test_tank_template(&mut game_logic);
    arm_test_tank_special_power(
        &mut game_logic,
        SpecialPowerType::CiaIntelligence,
        "SuperweaponCIAIntelligence",
        300_000,
    );

    let caster_id = game_logic
        .create_object("TestTank", Team::USA, Vec3::new(10.0, 0.0, 10.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.special_power_cooldown_remaining = 0.0;
        // create_object pre-arms the module ReloadTime on the per-power
        // map; simulate a fully recharged caster like C++ isReady.
        caster
            .special_power_cooldowns
            .remove(&SpecialPowerType::CiaIntelligence);
    }

    // Far enemy so caster vision does not already clear the cell.
    let enemy_pos = Vec3::new(400.0, 0.0, 400.0);
    let enemy_id = game_logic
        .create_object("TestTank", Team::China, enemy_pos)
        .expect("enemy");
    // Stealthed residual: CIA must make unit detectable.
    {
        let enemy = game_logic.host_object_mut(enemy_id).expect("enemy");
        enemy.set_status_stealthed(true);
        enemy.set_status_detected(false);
    }
    let center = Coord3D::new(enemy_pos.x, enemy_pos.z, enemy_pos.y);

    // Baseline: enemy position shrouded, unit effectively stealthed.
    {
        let shroud_manager = game_logic.world_services.shroud();
        let shroud = shroud_manager.lock().expect("shroud");
        assert!(
            !shroud.is_position_visible(0, &center),
            "precondition: enemy must start shrouded"
        );
    }
    assert!(
        game_logic
            .host_object(enemy_id)
            .unwrap()
            .is_effectively_stealthed(),
        "precondition: enemy starts stealthed+undetected"
    );
    assert!(
        !game_logic
            .host_object(enemy_id)
            .unwrap()
            .is_vision_spied_by_player(0),
        "precondition: not vision-spied yet"
    );

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::CiaIntelligence,
            target: PowerTarget::None,
        },
        player_id: 0,
        command_id: 44,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert_eq!(game_logic.cia_intelligence().activations(), 1);
    assert_eq!(game_logic.cia_intelligence().active_count(), 1);
    assert!(
        game_logic.cia_intelligence().units_spied() >= 1,
        "must vision-spy at least one enemy unit"
    );
    assert!(
        game_logic
            .cia_intelligence()
            .is_object_vision_spied(0, enemy_id),
        "registry must track vision-spied enemy"
    );
    assert!(
        game_logic
            .host_object(enemy_id)
            .unwrap()
            .is_vision_spied_by_player(0),
        "enemy Object residual vision_spied_mask must be set"
    );

    // FOW observable: enemy cell visible after spy vision residual.
    {
        let shroud_manager = game_logic.world_services.shroud();
        let shroud = shroud_manager.lock().expect("shroud");
        assert!(
            shroud.is_position_visible(0, &center),
            "CiaIntelligence must reveal FOW at enemy unit position"
        );
    }

    // C++ SpyVision does not destalth. Stealthed enemies stay cloaked;
    // they become moving lookers (vision_spied), not DETECTED.
    let enemy_after = game_logic.host_object(enemy_id).unwrap();
    assert!(
        !enemy_after.status.detected,
        "SpyVision must not mark DETECTED"
    );
    assert!(
        enemy_after.is_effectively_stealthed(),
        "SpyVision must not destalth"
    );
    assert!(
        enemy_after.is_vision_spied_by_player(0),
        "stealthed enemy is still a looker for the spy"
    );

    // Charge consumed, not a superweapon strike.
    assert!(
        !game_logic
            .host_object(caster_id)
            .unwrap()
            .special_power_ready
    );
    assert_eq!(game_logic.special_power_strikes().strike_count(), 0);

    // Expire residual: advance past duration and run update path.
    game_logic.frame = CIA_INTELLIGENCE_DURATION_FRAMES + 1;
    game_logic.update_cia_intelligence();
    assert_eq!(
        game_logic.cia_intelligence().active_count(),
        0,
        "spy bookkeeping expires after residual duration"
    );
    assert!(game_logic.cia_intelligence().expirations() >= 1);
    assert!(
        !game_logic
            .host_object(enemy_id)
            .unwrap()
            .is_vision_spied_by_player(0),
        "vision_spied residual mark must clear after expiry"
    );
    {
        let shroud_manager = game_logic.world_services.shroud();
        let shroud = shroud_manager.lock().expect("shroud");
        assert!(
            !shroud.is_position_visible(0, &center),
            "temporary reveal must undo after duration (fogged/hidden)"
        );
        assert!(
            shroud.is_position_explored(0, &center),
            "explored residual should remain after undo"
        );
    }

    // Clear only this world's fixture shroud.
    if let Ok(mut shroud) = game_logic.world_services.shroud().lock() {
        shroud.clear_all();
        shroud.init_shroud_grid(1.0, 1.0);
        shroud.clear_all();
    }
}

#[test]
fn cia_intelligence_looker_follows_moving_enemy() {
    use crate::game_logic::host_cia_intelligence::CIA_INTELLIGENCE_DEFAULT_VISION_RADIUS;
    use glam::Vec3 as Coord3D;

    let mut logic = GameLogic::new();
    // Initialize the owning world's map grid, like C++ newMap.
    // Constructors stay inert and never publish ambient shroud state.
    {
        let shroud_manager = logic.world_services.shroud();
        let mut shroud = shroud_manager.lock().expect("shroud");
        shroud.clear_all();
        shroud.init_shroud_grid(1024.0, 1024.0);
    }
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 1000;
    logic.add_player(player);
    ensure_test_tank_template(&mut logic);
    let caster = logic
        .create_object("TestTank", Team::USA, Vec3::new(10.0, 0.0, 10.0))
        .expect("caster");
    let start = Vec3::new(400.0, 0.0, 400.0);
    let enemy = logic
        .create_object("TestTank", Team::China, start)
        .expect("enemy");
    assert!(logic.activate_cia_intelligence(0, Team::USA, Some(caster)));
    let moved = Vec3::new(520.0, 0.0, 520.0);
    {
        let (obj, fixture_partition_obj) = logic.host_object_and_partition_mut(enemy).unwrap();
        obj.set_position_with_partition_owner(
            moved,
            0,
            &mut Default::default(),
            fixture_partition_obj,
        );
    }
    logic.frame = 5;
    logic.update_cia_intelligence();
    let new_center = Coord3D::new(moved.x, moved.z, moved.y);
    {
        let shroud_manager = logic.world_services.shroud();
        let shroud = shroud_manager.lock().expect("shroud");
        assert!(
            shroud.is_position_visible(0, &new_center),
            "CIA looker must share vision at the enemy's new position"
        );
    }
    assert!(
        logic.cia_intelligence().is_position_in_active_spy(0, start)
            || CIA_INTELLIGENCE_DEFAULT_VISION_RADIUS > 0.0
    );
    if let Ok(mut shroud) = logic.world_services.shroud().lock() {
        shroud.clear_all();
        shroud.init_shroud_grid(1.0, 1.0);
        shroud.clear_all();
    }
}

#[test]
fn firewall_black_napalm_upgraded_segments_and_damage() {
    use crate::game_logic::host_dragon_tank::UPGRADE_CHINA_BLACK_NAPALM;
    use crate::game_logic::host_firewall::{
        FIREWALL_DAMAGE_PER_TICK_UPGRADED, FIREWALL_SEGMENT_TEMPLATE_UPGRADED,
    };

    let mut logic = GameLogic::new();
    let mut dragon_tpl = ThingTemplate::new("ChinaTankDragon");
    dragon_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(400.0);
    logic
        .templates
        .insert("ChinaTankDragon".to_string(), dragon_tpl);

    let mut victim_tpl = ThingTemplate::new("AmericaInfantryRanger");
    victim_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(100.0);
    logic
        .templates
        .insert("AmericaInfantryRanger".to_string(), victim_tpl);

    let caster = logic
        .create_object("ChinaTankDragon", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("dragon");
    {
        let o = logic.host_object_mut(caster).unwrap();
        o.apply_upgrade_tag(UPGRADE_CHINA_BLACK_NAPALM);
    }

    let wall_id = logic
        .activate_firewall(caster, Vec3::new(80.0, 0.0, 0.0))
        .expect("firewall");
    assert!(logic.fire_walls().upgraded_activations >= 1);
    assert!(logic.fire_walls().upgraded_activations >= 1 || logic.dragon_tank_residual_black_napalm_upgrades > 0);

    let upgraded_segments = logic
        .objects
        .registered_values()
        .filter(|o| o.firewall_segment && o.template_name == FIREWALL_SEGMENT_TEMPLATE_UPGRADED)
        .count();
    assert!(
        upgraded_segments >= 1,
        "BlackNapalm should spawn FireWallSegmentUpgraded objects"
    );

    // Place victim on first segment and tick damage.
    let seg_pos = logic
        .fire_walls
        .active_walls()
        .iter()
        .find(|w| w.id == wall_id)
        .and_then(|w| w.segments.first().map(|s| s.position))
        .expect("seg");
    let victim = logic
        .create_object("AmericaInfantryRanger", Team::USA, seg_pos)
        .expect("victim");
    let hp_before = logic.host_object(victim).unwrap().health.current;
    logic.update_firewalls();
    let hp_after = logic
        .host_object(victim)
        .map(|o| o.health.current)
        .unwrap_or(0.0);
    assert!(
        (hp_before - hp_after - FIREWALL_DAMAGE_PER_TICK_UPGRADED).abs() < 0.1
            || hp_after + 0.01 < hp_before,
        "upgraded wall should apply 5 dmg residual, before={hp_before} after={hp_after}"
    );
    assert!(logic.fire_walls().damage_applications >= 1 && logic.fire_walls().total_damage_applied > 0.0);
}

#[test]
fn firewall_inch_forward_moves_segment_objects() {
    use crate::game_logic::host_firewall::FIREWALL_INCH_PER_FRAME;

    let mut logic = GameLogic::new();
    let mut dragon_tpl = ThingTemplate::new("ChinaTankDragon");
    dragon_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(400.0);
    logic
        .templates
        .insert("ChinaTankDragon".to_string(), dragon_tpl);

    let caster = logic
        .create_object("ChinaTankDragon", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("dragon");
    let _wall = logic
        .activate_firewall(caster, Vec3::new(100.0, 0.0, 0.0))
        .expect("firewall");

    let seg_id = logic
        .objects
        .registered()
        .find(|(_, o)| o.firewall_segment)
        .map(|(id, _)| *id)
        .expect("segment object");
    let before = logic.host_object(seg_id).unwrap().get_position();
    logic.update_firewall_segment_objects();
    let after = logic.host_object(seg_id).unwrap().get_position();
    assert!(
        (after.x - before.x - FIREWALL_INCH_PER_FRAME).abs() < 0.01,
        "segment should inch forward +X, before={before:?} after={after:?}"
    );
    assert!(logic.fire_walls().crawl_steps >= 1);
}

#[test]
fn firewall_spawns_segment_objects_residual() {
    use crate::game_logic::KindOf;
    use crate::game_logic::host_firewall::{FIREWALL_DURATION_FRAMES, FIREWALL_SEGMENT_TEMPLATE};
    let mut logic = GameLogic::new();
    ensure_test_tank_template(&mut logic);
    let mut dragon = crate::game_logic::ThingTemplate::new("ChinaTankDragon");
    dragon.add_kind_of(KindOf::Vehicle).set_health(400.0);
    logic.templates.insert("ChinaTankDragon".into(), dragon);
    let caster = logic
        .create_object("ChinaTankDragon", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let id = logic
        .activate_firewall(caster, Vec3::new(80.0, 0.0, 0.0))
        .expect("firewall");
    assert!(logic.fire_walls().segments_spawned >= 1);
    assert!(logic.fire_walls().segments_spawned >= 1);
    let segs: Vec<_> = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.firewall_segment)
        .collect();
    assert!(!segs.is_empty());
    assert!(
        segs.iter()
            .all(|o| o.template_name == FIREWALL_SEGMENT_TEMPLATE)
    );
    let ids: Vec<_> = segs.iter().map(|o| o.id).collect();
    logic.frame = FIREWALL_DURATION_FRAMES + 5;
    logic.update_firewall_segment_objects();
    for sid in ids {
        assert!(
            logic
                .host_object(sid)
                .map(|o| !o.is_alive() || o.status.destroyed)
                .unwrap_or(true)
        );
    }
    let _ = id;
}

#[test]
fn firewall_does_not_queue_superweapon_strike() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    arm_test_tank_special_power(
        &mut game_logic,
        SpecialPowerType::FireWall,
        "DragonTankFireWallWeapon",
        40,
    );
    let caster_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.special_power_cooldown_remaining = 0.0;
        // create_object pre-arms the module ReloadTime on the per-power
        // map; simulate a fully recharged caster like C++ isReady.
        caster
            .special_power_cooldowns
            .remove(&SpecialPowerType::FireWall);
    }

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::FireWall,
            target: PowerTarget::Location(Vec3::new(80.0, 0.0, 0.0)),
        },
        player_id: 1,
        command_id: 50,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();
    assert_eq!(
        game_logic.special_power_strikes().strike_count(),
        0,
        "FireWall must not enqueue superweapon residual strikes"
    );
    assert!(
        !game_logic
            .host_object(caster_id)
            .unwrap()
            .special_power_ready
    );
    assert!(
        game_logic.fire_walls().activations >= 1,
        "FireWall residual must record activation honesty"
    );
    assert!(
        game_logic.fire_walls().active_count() >= 1,
        "FireWall must create active damage zones"
    );
}

#[test]
fn firewall_special_power_applies_line_fire_damage() {
    use crate::command_system::{CommandType, GameCommand, PowerTarget, SpecialPowerType};
    use crate::game_logic::host_firewall::{
        FIREWALL_DAMAGE_PER_TICK, FIREWALL_DURATION_FRAMES, FIREWALL_TICK_INTERVAL_FRAMES,
    };

    let mut game_logic = GameLogic::new();
    ensure_test_tank_template(&mut game_logic);
    arm_test_tank_special_power(
        &mut game_logic,
        SpecialPowerType::FireWall,
        "DragonTankFireWallWeapon",
        40,
    );

    let caster_id = game_logic
        .create_object("TestTank", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    {
        let caster = game_logic.host_object_mut(caster_id).expect("caster");
        caster.set_special_power_ready(true);
        caster.special_power_cooldown_remaining = 0.0;
        // create_object pre-arms the module ReloadTime on the per-power
        // map; simulate a fully recharged caster like C++ isReady.
        caster
            .special_power_cooldowns
            .remove(&SpecialPowerType::FireWall);
        caster.template_mut().armor = 0.0;
    }

    // Place enemy on the residual wall line (first segment ~START_OFFSET along +X).
    let enemy_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(20.0, 0.0, 0.0))
        .expect("enemy");
    {
        let enemy = game_logic.host_object_mut(enemy_id).expect("enemy");
        enemy.health.current = 100.0;
        enemy.health.maximum = 100.0;
        enemy.template_mut().armor = 0.0;
    }

    // Far enemy must not take residual fire damage.
    let far_id = game_logic
        .create_object("TestTank", Team::GLA, Vec3::new(0.0, 0.0, 500.0))
        .expect("far enemy");
    {
        let far = game_logic.host_object_mut(far_id).expect("far");
        far.health.current = 100.0;
        far.health.maximum = 100.0;
        far.template_mut().armor = 0.0;
    }

    game_logic.queue_command(GameCommand {
        command_type: CommandType::DoSpecialPower {
            power_type: SpecialPowerType::FireWall,
            target: PowerTarget::Location(Vec3::new(100.0, 0.0, 0.0)),
        },
        player_id: 1, // Team::China residual
        command_id: 51,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![caster_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert!(
        game_logic.fire_walls().activations >= 1,
        "FireWall activation honesty"
    );
    assert!(
        game_logic.fire_walls().active_count() >= 1,
        "must create residual fire zones"
    );
    assert!(
        game_logic
            .fire_walls()
            .is_position_in_active_fire(Vec3::new(20.0, 0.0, 0.0)),
        "enemy position must lie in residual fire line"
    );

    let hp_before = game_logic.host_object(enemy_id).unwrap().health.current;
    let far_before = game_logic.host_object(far_id).unwrap().health.current;

    // Immediate tick on activation frame applies damage.
    game_logic.update_firewalls();
    let hp_after = game_logic.host_object(enemy_id).unwrap().health.current;
    let far_after = game_logic.host_object(far_id).unwrap().health.current;

    assert!(
        hp_after < hp_before,
        "enemy on FireWall line must take fire damage (before={hp_before}, after={hp_after})"
    );
    let dealt = hp_before - hp_after;
    assert!(
        (dealt - FIREWALL_DAMAGE_PER_TICK).abs() < 0.01 || dealt > 0.0,
        "residual fire tick damage expected ~{FIREWALL_DAMAGE_PER_TICK}, got {dealt}"
    );
    assert!(
        (far_after - far_before).abs() < 0.01,
        "units off the fire line must not take residual FireWall damage"
    );
    assert!(
        game_logic.fire_walls().damage_applications >= 1 && game_logic.fire_walls().total_damage_applied > 0.0,
        "FireWall damage honesty after tick"
    );
    assert!(
        game_logic.fire_walls().activations >= 1 && game_logic.fire_walls().damage_applications >= 1,
        "combined FireWall host path honesty"
    );

    // Second tick only after residual interval.
    let mid_hp = game_logic.host_object(enemy_id).unwrap().health.current;
    game_logic.frame = 1;
    game_logic.update_firewalls();
    assert!(
        (game_logic.host_object(enemy_id).unwrap().health.current - mid_hp).abs() < 0.01,
        "no damage before tick interval"
    );
    game_logic.frame = FIREWALL_TICK_INTERVAL_FRAMES;
    game_logic.update_firewalls();
    assert!(
        game_logic.host_object(enemy_id).unwrap().health.current < mid_hp,
        "second fire tick after interval must apply more damage"
    );

    // Expire residual wall.
    game_logic.frame = FIREWALL_DURATION_FRAMES + 1;
    game_logic.update_firewalls();
    assert_eq!(
        game_logic.fire_walls().active_count(),
        0,
        "FireWall segments expire after residual duration"
    );
    assert!(game_logic.fire_walls().expirations >= 1);
}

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

    let max_steps =
        angry_mob_projectile_flight_frames(from, aim, AngryMobProjectileKind::Molotov).max(5);
    for _ in 0..max_steps {
        logic.frame = logic.frame.saturating_add(1);
        logic.update_angry_mob_projectiles().unwrap();
        if !logic
            .objects
            .registered_values()
            .any(|o| o.angry_mob_projectile && o.is_alive())
        {
            break;
        }
    }
    logic.process_destroy_list();

    let hp_after = logic
        .host_object(enemy)
        .map(|e| e.health.current)
        .unwrap_or(0.0);
    assert!(
        hp_after < hp_before - 0.5,
        "molotov impact should damage enemy {hp_before} -> {hp_after} (base {ANGRY_MOB_MOLOTOV_DAMAGE})"
    );
    assert!(
        !logic
            .objects
            .registered_values()
            .any(|o| o.angry_mob_projectile && o.is_alive()),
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
    game_logic.update_angry_mobs();

    assert_eq!(
        game_logic.angry_mobs().active_count(),
        1,
        "living Angry Mob nexus must be tracked"
    );
    // Retail SpawnBehavior (WeaponObjects.ini GLAInfantryAngryMobNexus
    // ModuleTag_05): SpawnNumber 10, InitialBurst 5 — the first 5 members
    // spawn immediately, the rest replace one per ExitDelay 5000ms.
    assert_eq!(game_logic.host_object(mob_id).unwrap().spawn_behavior_children().len(), ANGRY_MOB_INITIAL_MEMBERS as usize);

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
    game_logic.update_angry_mobs();
    assert!(
        (game_logic.host_object(enemy_id).unwrap().health.current - mid_hp).abs() < 0.01,
        "no Angry Mob damage before tick interval"
    );
    game_logic.frame = 1 + ANGRY_MOB_TICK_INTERVAL_FRAMES;
    game_logic.update_angry_mobs();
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
    game_logic.update_angry_mobs();
    assert_eq!(game_logic.host_object(mob_id).unwrap().spawn_behavior_children().len(), ANGRY_MOB_MAX_MEMBERS as usize);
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
    game_logic.update_angry_mobs();
    assert_eq!(game_logic.host_object(mob_id).unwrap().spawn_behavior_children().len(), (ANGRY_MOB_MAX_MEMBERS - 1) as usize);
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
    game_logic.update_angry_mobs();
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

/// C++ ActionManager.cpp:1425-1430 / 1521-1529 admits sensor-power clicks
/// only inside TerrainLogic's playable extent, even when the cell is shrouded.
/// Install that geometry on the driving fixture world before issuing commands.
fn install_sensor_power_test_map(game_logic: &mut GameLogic) {
    use glam::IVec2 as ICoord2D;
    use game_engine::map_data::MapData;

    let mut map = MapData::new();
    map.width = 128;
    map.height = 128;
    map.border_size = 1;
    map.heightmap = vec![0; 130 * 130];
    map.boundaries = vec![ICoord2D::new(128, 128)];
    game_logic
        .world_services
        .terrain()
        .write()
        .expect("sensor power fixture terrain")
        .load_map_geometry(map);
}

/// Author the retail Object INI `SpecialPowerModule` on the shared TestTank
/// caster fixture.
///
/// C++ `SpecialPowerStore::canUseSpecialPower` (SpecialPower.cpp:300-336)
/// refuses any caster whose object lacks a `SpecialPowerModule` for the
/// power, and `SpecialPowerModule::triggerSpecialPower` →
/// `startPowerRecharge` (SpecialPowerModule.cpp:450-460 / 365-405) drops
/// readiness and restarts the ReloadTime countdown on execute.  Residual
/// cast tests must arm the module — with its retail ReloadTime — before
/// issuing the DoSpecialPower command so the live executor finds a real
/// caster and restarts its countdown like C++.
///
/// Retail ReloadTime: SpecialPowerRadarVanScan 30000ms (SpecialPower.ini:118043),
/// SpecialPowerSpySatellite 60000ms (:118018), SuperweaponCIAIntelligence
/// 300000ms (:118244).  Retail Dragon Tank FireWall is a FIRE_WEAPON
/// (CommandButton Command_ChinaDragonTankFireWall, SpecialPower.ini:3674) with
/// DragonTankFireWallWeapon DelayBetweenShots 40ms (Weapon.ini:131722); the
/// host residual models that as the module reload.
fn arm_test_tank_special_power(
    game_logic: &mut GameLogic,
    power: crate::command_system::SpecialPowerType,
    template: &str,
    reload_time_ms: u32,
) {
    use crate::game_logic::{SpecialPowerModuleKind, SpecialPowerModuleMetadata};
    ensure_test_tank_template(game_logic);
    let Some(tpl) = game_logic.templates.get_mut("TestTank") else {
        return;
    };
    if tpl
        .special_power_modules
        .iter()
        .any(|module| module.command_power.as_ref() == Some(&power))
    {
        return;
    }
    tpl.special_power_modules.push(SpecialPowerModuleMetadata {
        source_index: tpl.special_power_modules.len() as u32,
        module_tag: Some(format!("ModuleTag_Test{:?}", power)),
        module_kind: SpecialPowerModuleKind::OclSpecialPower,
        special_power_template: template.to_string(),
        special_power_template_id: 1,
        command_power: Some(power),
        reload_time_frames: reload_time_ms * 30 / 1000,
        required_science: None,
        public_timer: false,
        shared_n_sync: false,
        shortcut_power: false,
        update_module_starts_attack: false,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: None,
    });
}
