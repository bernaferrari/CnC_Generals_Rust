use super::*;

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
    truck.docking.supply_truck_metadata = Some(SupplyTruckMetadata {
        max_boxes: 4,
        warehouse_scan_distance: 700.0,
        warehouse_delay_frames: 0,
        center_delay_frames: 0,
        upgraded_supply_boost: 0,
    });
    logic.definitions.templates.insert(truck.name.clone(), truck);
    let mut warehouse = ThingTemplate::new("ParitySupplyWarehouse");
    warehouse
        .add_kind_of(KindOf::SupplySource)
        .set_health(100.0);
    warehouse.docking.dock_kind = DockKind::SupplyWarehouse;
    logic.definitions.templates.insert(warehouse.name.clone(), warehouse);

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
        object.work.supply.force_pending = true;
        object.work.supply.truck_state = crate::game_logic::SupplyTruckState::Wanting;
        object.set_ai_state(
            AIState::Idle,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    let _ = logic.update_support_states(&[collector], 1.0 / 30.0);

    let collector_after = logic.host_object(collector).expect("collector after");
    assert_eq!(collector_after.targeting.target, Some(legal));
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
    truck.docking.supply_truck_metadata = Some(SupplyTruckMetadata {
        max_boxes: 4,
        warehouse_scan_distance: 100.0,
        warehouse_delay_frames: 0,
        center_delay_frames: 0,
        upgraded_supply_boost: 0,
    });
    logic.definitions.templates.insert(truck.name.clone(), truck);
    let mut warehouse = ThingTemplate::new("PreferredParityWarehouse");
    warehouse
        .add_kind_of(KindOf::SupplySource)
        .set_health(100.0);
    warehouse.docking.dock_kind = DockKind::SupplyWarehouse;
    logic.definitions.templates.insert(warehouse.name.clone(), warehouse);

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
        object.work.supply.preferred_dock_id = Some(preferred);
        object.work.supply.force_pending = true;
        object.work.supply.truck_state = SupplyTruckState::Wanting;
        object.set_ai_state(
            AIState::Idle,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    let _ = logic.update_support_states(&[collector], 1.0 / 30.0);
    assert_eq!(
        logic.host_object(collector).unwrap().targeting.target,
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
        object.work.supply.preferred_dock_id = Some(preferred);
        object.work.supply.force_pending = true;
        object.work.supply.truck_state = SupplyTruckState::Wanting;
        object.set_ai_state(
            AIState::Idle,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let _ = logic.update_support_states(&[collector], 1.0 / 30.0);
    assert_eq!(logic.host_object(collector).unwrap().targeting.target, Some(nearer));
}

#[test]
fn supply_wanting_falls_back_when_preferred_warehouse_approach_is_full() {
    use crate::game_logic::{DockKind, SupplyTruckMetadata, SupplyTruckState};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Collector", true));
    let mut truck = ThingTemplate::new("BlockedPreferredTruck");
    truck.add_kind_of(KindOf::Harvester).set_health(100.0);
    truck.docking.supply_truck_metadata = Some(SupplyTruckMetadata {
        max_boxes: 4,
        warehouse_scan_distance: 100.0,
        warehouse_delay_frames: 0,
        center_delay_frames: 0,
        upgraded_supply_boost: 0,
    });
    logic.definitions.templates.insert(truck.name.clone(), truck);
    let mut warehouse = ThingTemplate::new("BlockedPreferredWarehouse");
    warehouse
        .add_kind_of(KindOf::SupplySource)
        .set_health(100.0);
    warehouse.docking.dock_kind = DockKind::SupplyWarehouse;
    logic.definitions.templates.insert(warehouse.name.clone(), warehouse);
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
        object.work.supply.preferred_dock_id = Some(preferred);
        object.work.supply.force_pending = true;
        object.work.supply.truck_state = SupplyTruckState::Wanting;
        object.set_ai_state(
            AIState::Idle,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    let _ = logic.update_support_states(&[collector], 1.0 / 30.0);

    assert_eq!(logic.host_object(collector).unwrap().targeting.target, Some(nearer));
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
    truck.docking.supply_truck_metadata = Some(crate::game_logic::SupplyTruckMetadata {
        max_boxes: 1,
        warehouse_scan_distance: 700.0,
        warehouse_delay_frames: 0,
        center_delay_frames: 0,
        upgraded_supply_boost: 0,
    });
    logic.definitions.templates.insert(truck.name.clone(), truck);

    let mut center = ThingTemplate::new(CENTER_QUEUE_CENTER);
    center
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::SupplyCenter)
        .set_health(500.0);
    center.docking.dock_kind = crate::game_logic::DockKind::SupplyCenter;
    center.docking.dock_number_approach_positions = Some(1);
    logic.definitions.templates.insert(center.name.clone(), center);
}

fn complete_one_slot_center(logic: &mut GameLogic, center_id: ObjectId) {
    let center = logic.host_object_mut(center_id).expect("center");
    center.display.selection_radius = 40.0;
    center.set_status_under_construction(false);
    center.work.construction.percent = 1.0;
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
        object.work.supply.preferred_dock_id = preferred;
        object.work.supply.force_pending = true;
        object.work.supply.truck_state = crate::game_logic::SupplyTruckState::Wanting;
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
        object.work.supply.truck_state,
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
        logic.host_object(collector).expect("collector").work.supply.truck_state,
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
    truck.docking.supply_truck_metadata = Some(SupplyTruckMetadata {
        max_boxes: 4,
        warehouse_scan_distance: 700.0,
        warehouse_delay_frames: 0,
        center_delay_frames: 0,
        upgraded_supply_boost: 0,
    });
    logic.definitions.templates.insert(truck.name.clone(), truck);
    let mut warehouse = ThingTemplate::new("TransitParityWarehouse");
    warehouse
        .add_kind_of(KindOf::SupplySource)
        .set_health(100.0);
    warehouse.docking.dock_kind = DockKind::SupplyWarehouse;
    logic.definitions.templates.insert(warehouse.name.clone(), warehouse);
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
        object.work.supply.truck_state = SupplyTruckState::DockingWarehouse;
        object.work.supply.next_dock_action_frame = 0;
    }
    // The source is legal when the dock session is admitted and the truck
    // starts travelling. C++ AIDock does not re-run ActionManager at action().
    assert_eq!(logic.try_claim_dock_for_test(dock, collector).expect("result"), false);
    logic
        .roster.players
        .get_mut(&1)
        .unwrap()
        .set_map_relationship(0, Relationship::Enemies);
    logic
        .roster.players
        .get_mut(&0)
        .unwrap()
        .set_map_relationship(1, Relationship::Enemies);
    // Complete the trip after the relationship changes, then exercise the
    // dock action phase. The C++ action checks stock and proximity only.
    logic.set_fixture_object_position(collector, Vec3::new(1.0, 0.0, 0.0));

    let _ = logic.update_support_states(&[collector, dock], 1.0 / 30.0);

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
        truck.docking.supply_truck_metadata = Some(SupplyTruckMetadata {
            max_boxes: 4,
            warehouse_scan_distance: scan,
            warehouse_delay_frames: 0,
            center_delay_frames: 0,
            upgraded_supply_boost: 0,
        });
        logic.definitions.templates.insert(truck.name.clone(), truck);
        let mut warehouse = ThingTemplate::new("ScanBoundaryWarehouse");
        warehouse
            .add_kind_of(KindOf::SupplySource)
            .set_health(100.0);
        warehouse.docking.dock_kind = DockKind::SupplyWarehouse;
        logic.definitions.templates.insert(warehouse.name.clone(), warehouse);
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
            object.work.supply.preferred_dock_id = preferred.then_some(source);
            object.work.supply.force_pending = true;
            object.work.supply.truck_state = SupplyTruckState::Wanting;
            object.set_ai_state(
                AIState::Idle,
                0,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
        }
        let _ = logic.update_support_states(&[collector], 1.0 / 30.0);
        logic.host_object(collector).unwrap().targeting.target == Some(source)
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
        object.work.supply.preferred_dock_id = Some(former_source);
        object.set_carried_supply_boxes(1);
        object.set_ai_state(
            AIState::ReturningResources,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        object.work.supply.truck_state = SupplyTruckState::DockingCenter;
        object.work.supply.next_dock_action_frame = 0;
    }
    // Change the preferred warehouse while returning. The source that was
    // preferred on departure has become enemy-owned; a new WANTING session
    // must query a legal destination after the center deposit.
    logic.host_object_mut(collector).unwrap().work.supply.preferred_dock_id = Some(preferred);

    let _ = logic.update_support_states(&[collector, center_id], 1.0 / 30.0);

    assert_eq!(
        logic
            .host_object(collector)
            .unwrap()
            .carried_supply_boxes(),
        0
    );
    assert_eq!(
        logic.host_object(collector).unwrap().targeting.target,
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
fn active_supply_delivery_finishes_when_another_carrier_fills_the_waiting_line() {
    let mut logic = one_slot_center_world();
    let center = logic
        .create_object_for_player(CENTER_QUEUE_CENTER, 0, Vec3::ZERO)
        .unwrap();
    complete_one_slot_center(&mut logic, center);
    let active = spawn_loaded_center_collector(&mut logic, Vec3::X * 20., Some(center));
    for _ in 0..2 {
        logic.update_support_states(&[active], 1. / 30.).unwrap();
    }
    assert_eq!(
        logic.host_object(center).unwrap().work.docking.active_docker,
        Some(active)
    );
    let waiting = fill_one_slot_center(&mut logic, center);
    logic.update_support_states(&[active], 1. / 30.).unwrap();
    assert_eq!(logic.host_object(active).unwrap().carried_supply_boxes(), 0);
    assert_eq!(logic.host_object(center).unwrap().work.docking.active_docker, None);
    assert!(center_queue_owner(&logic, center, waiting));
    assert_eq!(logic.take_supply_dropoff_events().len(), 1);
}

#[test]
fn selling_the_only_center_releases_the_dock_and_keeps_cargo_for_its_replacement() {
    let mut logic = one_slot_center_world();
    let center = logic
        .create_object_for_player(CENTER_QUEUE_CENTER, 0, Vec3::ZERO)
        .unwrap();
    complete_one_slot_center(&mut logic, center);
    let carrier = spawn_loaded_center_collector(&mut logic, Vec3::X * 20., Some(center));
    for _ in 0..2 {
        logic.update_support_states(&[carrier], 1. / 30.).unwrap();
    }
    assert_eq!(
        logic.host_object(center).unwrap().work.docking.active_docker,
        Some(carrier)
    );
    logic.host_object_mut(center).unwrap().set_status_sold(true);
    logic.update_support_states(&[carrier], 1. / 30.).unwrap();
    assert_eq!(logic.host_object(center).unwrap().work.docking.active_docker, None);
    assert_eq!(
        logic.host_object(carrier).unwrap().carried_supply_boxes(),
        1
    );
    assert!(logic.take_supply_dropoff_events().is_empty());

    let replacement = logic
        .create_object_for_player(CENTER_QUEUE_CENTER, 0, Vec3::X * 40.)
        .unwrap();
    complete_one_slot_center(&mut logic, replacement);
    for _ in 0..4 {
        logic.update_support_states(&[carrier], 1. / 30.).unwrap();
    }
    assert_eq!(
        logic.host_object(carrier).unwrap().carried_supply_boxes(),
        0
    );
    let payments = logic.take_supply_dropoff_events();
    assert_eq!(payments.len(), 1);
    assert_eq!(payments[0].carried_amount, logic.supply_box_value() as u32);
}
