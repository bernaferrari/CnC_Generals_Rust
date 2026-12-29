#[test]
fn dock_uses_controlling_player_for_centers_and_relationship_for_warehouses() {
    use super::super::CommandExecutor;
    use crate::game_logic::{DockKind, GameLogic, KindOf, Player, Team, ThingTemplate};
    use game_engine::common::game_common::Relationship;
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA slot 0", true));
    logic.add_player(Player::new(1, Team::USA, "USA slot 1", false));

    let mut collector = ThingTemplate::new("DockOwnerCollector");
    collector
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Harvester)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("DockOwnerCollector".to_string(), collector);

    let mut center = ThingTemplate::new("DockOwnerCenter");
    center.add_kind_of(KindOf::Structure).set_health(1_000.0);
    center.docking.dock_kind = DockKind::SupplyCenter;
    logic
        .definitions.templates
        .insert("DockOwnerCenter".to_string(), center);

    let mut warehouse = ThingTemplate::new("DockOwnerWarehouse");
    warehouse.add_kind_of(KindOf::Structure).set_health(1_000.0);
    warehouse.docking.dock_kind = DockKind::SupplyWarehouse;
    warehouse.docking.dock_starting_boxes = Some(1);
    logic
        .definitions.templates
        .insert("DockOwnerWarehouse".to_string(), warehouse);

    let collector_id = logic
        .create_object("DockOwnerCollector", Team::USA, Vec3::ZERO)
        .expect("collector");
    let center_id = logic
        .create_object("DockOwnerCenter", Team::USA, Vec3::new(30.0, 0.0, 0.0))
        .expect("center");
    let warehouse_id = logic
        .create_object("DockOwnerWarehouse", Team::USA, Vec3::new(60.0, 0.0, 0.0))
        .expect("warehouse");
    {
        let collector = logic
            .host_object_mut(collector_id)
            .expect("collector object");
        collector.owner_player_id = Some(0);
        collector.work.stored_resources.supplies = 1;
    }
    for id in [center_id, warehouse_id] {
        let target = logic.host_object_mut(id).expect("dock target");
        target.owner_player_id = Some(1);
    }
    logic
        .get_player_mut(1)
        .expect("slot 1")
        .set_map_relationship(0, Relationship::Enemies);

    // C++ ActionManager::canTransferSuppliesAt: SupplyCenter checks pointer
    // equality of controlling players, not faction/alliance equality.
    {
        let exec = CommandExecutor::new(&mut logic, 0);
        assert_eq!(exec.can_issue_dock(collector_id, center_id), None);
        // An enemy warehouse remains refused even with the same faction.
        assert_eq!(exec.can_issue_dock(collector_id, warehouse_id), None);
    }

    logic
        .get_player_mut(1)
        .expect("slot 1")
        .set_map_relationship(0, Relationship::Neutral);
    assert_eq!(
        CommandExecutor::new(&mut logic, 0).can_issue_dock(collector_id, warehouse_id),
        Some(DockKind::SupplyWarehouse)
    );

    logic
        .get_player_mut(1)
        .expect("slot 1")
        .set_map_relationship(0, Relationship::Allies);
    logic.get_player_mut(0).expect("slot 0").alliance_team = 7;
    logic.get_player_mut(1).expect("slot 1").alliance_team = 7;
    let exec = CommandExecutor::new(&mut logic, 0);
    assert_eq!(
        exec.can_issue_dock(collector_id, warehouse_id),
        Some(DockKind::SupplyWarehouse),
        "allied owners may collect from a warehouse"
    );
    assert_eq!(
        exec.can_issue_dock(collector_id, center_id),
        None,
        "allied is still not the same controller for a SupplyCenter"
    );
}

#[test]
fn return_to_base_prefers_exact_owner_producer_and_only_allows_explicitly_allied_fallback() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, ParkingPlaceMetadata, Player, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    // Slots 0 and 1 deliberately share a faction but begin as enemies.  A
    // faction/name shortcut would incorrectly send the first unbound jet to
    // the nearer slot-1 airfield.
    logic.add_player(Player::new(0, Team::USA, "USA slot 0", true));
    logic.add_player(Player::new(1, Team::USA, "USA slot 1", false));
    logic.add_player(Player::new(2, Team::China, "China slot 2", false));

    let parking = ParkingPlaceMetadata {
        num_rows: 1,
        num_cols: 1,
        approach_height: 37.0,
        landing_deck_height_offset: 4.0,
        has_runways: false,
        park_in_hangars: true,
        heal_amount_per_second: 10.0,
    };
    for name in ["RTBExactOwnerAirfield", "RTBAlternateAirfield"] {
        let mut airfield = ThingTemplate::new(name);
        airfield
            .add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::FSAirfield)
            .set_health(1_000.0);
        airfield.docking.parking_place = Some(parking.clone());
        logic.definitions.templates.insert(name.to_string(), airfield);
    }
    let mut jet = ThingTemplate::new("RTBOwnerJet");
    jet.add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic.definitions.templates.insert("RTBOwnerJet".to_string(), jet);

    let owner_airfield = logic
        .create_object_for_player("RTBExactOwnerAirfield", 0, Vec3::new(80.0, 0.0, 0.0))
        .expect("slot-0 airfield");
    let same_faction_other_player_airfield = logic
        .create_object_for_player("RTBAlternateAirfield", 1, Vec3::new(2.0, 0.0, 0.0))
        .expect("slot-1 airfield");
    let enemy_airfield = logic
        .create_object_for_player("RTBAlternateAirfield", 2, Vec3::new(4.0, 0.0, 0.0))
        .expect("enemy airfield");

    // C++ JetAIUpdate first asks getPP(producerID).  Its exact controller is
    // the authority here, even though two invalid alternates are closer.
    let producer_jet = logic
        .create_object_for_player("RTBOwnerJet", 0, Vec3::ZERO)
        .expect("producer jet");
    logic
        .host_object_mut(producer_jet)
        .expect("producer jet object")
        .work.producer_id = Some(owner_airfield);
    {
        let mut executor = CommandExecutor::new(&mut logic, 0);
        assert!(
            executor.execute_return_to_base(&[producer_jet]) == CommandResult::Success);
    }
    // C++ JetOrHeliReturnForLandingState (JetAIUpdate.cpp:1509-1545) only
    // reserves the producer parking space and assigns the approach goal on
    // the command frame; the jet docks after later state-machine ticks.  The
    // reservation must exist immediately, but containment waits for arrival.
    {
        let jet = logic.host_object(producer_jet).expect("producer jet");
        assert_eq!(jet.work.producer_id, Some(owner_airfield));
        assert_eq!(logic.aircraft_parking_stall(producer_jet), Some(0));
        assert_ne!(
            jet.transit.contained_by,
            Some(owner_airfield),
            "C++ jets land via approach/taxi legs, not instant docking"
        );
    }
    // Advance past the approach leg: consume the assigned path exactly as
    // movement ticks would, then let the RTB tick progress to the dock.
    {
        let jet = logic
            .host_object_mut(producer_jet)
            .expect("producer jet object");
        jet.movement.clear_path();
        jet.movement.target_position = None;
        jet.set_status_moving(false);
    }
    assert!(logic.try_return_to_base_rearm(producer_jet));
    let producer_jet_object = logic
        .host_object(producer_jet)
        .expect("parked producer jet");

    // Remove the exact owner field.  The only remaining candidates are a
    // same-faction other player and a genuine enemy; neither is an ally.
    logic
        .host_object_mut(owner_airfield)
        .expect("owner airfield")
        .status
        .sold = true;
    let rejected_jet = logic
        .create_object_for_player("RTBOwnerJet", 0, Vec3::ZERO)
        .expect("rejected jet");
    {
        let mut executor = CommandExecutor::new(&mut logic, 0);
        assert!(
            executor.execute_return_to_base(&[rejected_jet]) == CommandResult::InvalidCommand);
    }
    let rejected = logic
        .host_object(rejected_jet)
        .expect("rejected jet object");
    assert_eq!(rejected.transit.contained_by, None);
    assert_eq!(rejected.work.producer_id, None);
    assert_eq!(logic.aircraft_parking_stall(rejected_jet), None);
    assert_ne!(rejected.transit.contained_by, Some(enemy_airfield));

    // Once the two separate player slots are explicitly allied, C++
    // ALLOW_ALLIES fallback may choose the actual ParkingPlaceBehavior.
    logic.get_player_mut(0).expect("slot 0").alliance_team = 17;
    logic.get_player_mut(1).expect("slot 1").alliance_team = 17;
    let allied_fallback_jet = logic
        .create_object_for_player("RTBOwnerJet", 0, Vec3::ZERO)
        .expect("allied fallback jet");
    {
        let mut executor = CommandExecutor::new(&mut logic, 0);
        assert!(
            executor.execute_return_to_base(&[allied_fallback_jet]) == CommandResult::Success);
    }
    // Same C++ landing semantics as leg 1: consume the assigned approach
    // leg, then let the RTB tick progress to the dock.
    {
        let jet = logic
            .host_object_mut(allied_fallback_jet)
            .expect("allied fallback jet object");
        jet.movement.clear_path();
        jet.movement.target_position = None;
        jet.set_status_moving(false);
    }
    assert!(logic.try_return_to_base_rearm(allied_fallback_jet));
    let allied = logic
        .host_object(allied_fallback_jet)
        .expect("allied fallback jet object");
    assert_eq!(allied.transit.contained_by,
        Some(same_faction_other_player_airfield),
        "only an explicit player alliance may unlock alternate-airfield RTB"
    );
    assert_eq!(logic.aircraft_parking_stall(allied_fallback_jet), Some(0));

    // The fallback remains relationship-authorized because it owns an actual
    // reserved slot; it must not be reclassified as a same-owner producer or
    // release/reacquire capacity on each RTB update.
    {
        let mut executor = CommandExecutor::new(&mut logic, 0);
        assert!(
            executor.execute_return_to_base(&[allied_fallback_jet]) == CommandResult::Success);
    }
    let allied_again = logic
        .host_object(allied_fallback_jet)
        .expect("persisted allied fallback reservation");
    assert_eq!(allied_again.work.producer_id,
        Some(same_faction_other_player_airfield)
    );
    assert_eq!(logic.aircraft_parking_stall(allied_fallback_jet), Some(0));
}

#[test]
fn railed_transport_command_fails_closed_without_pathprefix_runtime() {
    use super::super::CommandExecutor;
    use crate::assets::ReceivingObjectContent;
    use crate::command_system::CommandResult;
    use crate::game_logic::{AIState, ContainModuleKind, DockKind, GameLogic, Player, Team};
    use glam::Vec3;

    // This is deliberately an arbitrary identity rather than a train/ferry
    // name.  Its only authority comes from the same retail behavior modules
    // as AutoFerry: contain, railed AI with PathPrefixName, and railed dock.
    let content = ReceivingObjectContent::from_sources([(
        "retail_railed_transport_executor_probe.ini".to_owned(),
        r#"
Object ArbitraryWaterCarrier
  KindOf = VEHICLE SELECTABLE TRANSPORT
  Body = ActiveBody CarrierBody
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = RailedTransportContain ModuleTag_03
    Slots = 2
    AllowInsideKindOf = INFANTRY VEHICLE BOAT
  End
  Behavior = RailedTransportAIUpdate ModuleTag_05
    PathPrefixName = Ferry
  End
  Behavior = RailedTransportDockUpdate ModuleTag_06
    NumberApproachPositions = 9
    PullInsideDuration = 4500
    PushOutsideDuration = 4500
    ToleranceDistance = 400.0
  End
End
Object RetailRailedPassenger
  KindOf = INFANTRY SELECTABLE
  Body = ActiveBody PassengerBody
    MaxHealth = 100
    InitialHealth = 100
  End
End
"#
        .to_owned(),
    )])
    .expect("admit retail-shaped railed transport and passenger");
    let definition = content
        .projections()
        .get("ArbitraryWaterCarrier")
        .expect("railed transport definition");
    assert!(definition.behavior_modules.iter().any(|module| {
        module
            .class_name
            .eq_ignore_ascii_case("RailedTransportAIUpdate")
            && module.attribute("PathPrefixName") == Some("Ferry")
    }));

    let mut logic = GameLogic::new();
    // The authored host projection and typed module definitions must come
    // from the same receiving source; a bare projection cannot spawn.
    logic.admit_receiving_module_content(content).unwrap();
    logic.add_player(Player::new(0, Team::USA, "Railed fixture", true));
    let carrier_template = logic.definitions.templates.get("ArbitraryWaterCarrier").unwrap();
    assert_eq!(carrier_template.docking.dock_kind, DockKind::RailedTransport);
    assert_eq!(carrier_template.transport.railed_path_prefix_name, "Ferry");
    assert_eq!(
        carrier_template.transport.contain_module.kind,
        ContainModuleKind::RailedTransport
    );
    assert_eq!(carrier_template.transport.contain_module.slots, Some(2));

    let carrier = logic
        .create_object("ArbitraryWaterCarrier", Team::USA, Vec3::ZERO)
        .expect("railed transport object");
    let rider = logic
        .create_object("RetailRailedPassenger", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .expect("passenger");
    let original_path = vec![Vec3::new(40.0, 0.0, 20.0), Vec3::new(80.0, 0.0, 25.0)];
    let original_target = Some(Vec3::new(80.0, 0.0, 25.0));
    let frame = logic.timing.frame;
    {
        let ferry = logic.host_object_mut(carrier).expect("carrier");
        assert!(ferry.add_occupant(rider));
        ferry.movement.set_path_coords(original_path.clone());
        ferry.movement.target_position = original_target;
        ferry.movement.path_cursor = ferry.movement.path.cursor_at_ordinal(1);
        ferry.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    {
        let (passenger, partition) = logic
            .host_object_and_partition_mut(rider)
            .expect("passenger");
        passenger.set_contained_by_with_partition_owner(Some(carrier), true, partition);
        passenger.set_ai_state(
            AIState::Docked,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    let result = {
        let mut executor = CommandExecutor::new(&mut logic, 0);
        executor.execute_railed_transport(&[carrier])
    };
    assert_eq!(result, CommandResult::InvalidCommand);

    // No StartNN/EndNN pairs in leftover terrain or the host overlay:
    // ExecuteRailedTransport must not masquerade as Evacuate or a generic Move.

    let ferry = logic.host_object(carrier).expect("carrier after rejection");
    assert_eq!(ferry.contained_units(), vec![rider]);
    assert_eq!(ferry.movement.path.coords(), original_path);
    assert_eq!(ferry.movement.target_position, original_target);
    assert_eq!(ferry.movement.path.cursor_ordinal(&ferry.movement.path_cursor), 1);
    assert_eq!(ferry.ai_state(), AIState::Idle);
    let passenger = logic.host_object(rider).expect("passenger after rejection");
    assert_eq!(passenger.transit.contained_by, Some(carrier));
    assert_eq!(passenger.ai_state(), AIState::Docked);
}
