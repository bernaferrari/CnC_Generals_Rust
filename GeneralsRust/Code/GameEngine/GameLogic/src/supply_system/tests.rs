#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::system::xfer_load::XferLoad;
    use game_engine::system::xfer_save::XferSave;
    use std::io::Cursor;

    #[test]
    fn supply_truck_xfer_preserves_cpp_saved_fields() {
        let data = SupplyTruckAIUpdateData {
            max_boxes: 4,
            ..Default::default()
        };
        let mut original = SupplyTruckAIUpdate::new(data.clone(), 42, 3);
        original.state = SupplyTruckState::Docking;
        original.number_boxes = 2;
        original.preferred_dock = Some(9001);
        original.force_wanting_state = true;
        original.force_busy_state = true;

        let mut bytes = Vec::new();
        {
            let cursor = Cursor::new(&mut bytes);
            let mut save = XferSave::new(cursor, 1);
            original.xfer(&mut save).unwrap();
        }

        let mut loaded = SupplyTruckAIUpdate::new(data, 42, 3);
        loaded.force_busy_state = false;
        {
            let cursor = Cursor::new(bytes.as_slice());
            let mut load = XferLoad::new(cursor, 1);
            loaded.xfer(&mut load).unwrap();
        }

        assert_eq!(loaded.state, SupplyTruckState::Docking);
        assert_eq!(loaded.number_boxes, 2);
        assert_eq!(loaded.preferred_dock, Some(9001));
        assert!(loaded.force_wanting_state);
        assert!(!loaded.force_busy_state);
    }

    #[test]
    fn supply_truck_reads_both_shared_definition_types_after_xfer() {
        use crate::object::update::ai_update::chinook_ai_update::ChinookAIUpdateModuleData;
        use crate::object::update::ai_update::supply_truck_ai_update::SupplyTruckAIUpdateModuleData;
        use game_engine::common::thing::module::ModuleDataHandle;

        let mut chinook = ChinookAIUpdateModuleData::default();
        chinook.max_boxes_data = 5;
        chinook.center_delay = 17;
        chinook.warehouse_scan_distance = 48.0;
        let mut supply = SupplyTruckAIUpdateModuleData::default();
        supply.max_boxes_data = 7;
        supply.warehouse_delay = 23;
        supply.warehouse_scan_distance = 64.0;

        for (handle, mut changed, capacity, delay, distance, warehouse) in [
            (ModuleDataHandle::new(ChinookAIUpdateModuleData::default()), Box::new(chinook) as Box<dyn game_engine::common::thing::module::ModuleData>, 5, 17, 48.0, false),
            (ModuleDataHandle::new(SupplyTruckAIUpdateModuleData::default()), Box::new(supply) as Box<dyn game_engine::common::thing::module::ModuleData>, 7, 23, 64.0, true),
        ] {
            let truck = SupplyTruckAIUpdate::new_with_module_data(handle.clone(), 42, 3);
            let peer = SupplyTruckAIUpdate::new_with_module_data(handle.clone(), 43, 3);
            let separate = SupplyTruckAIUpdate::new(SupplyTruckAIUpdateData::default(), 44, 3);
            assert_eq!(truck.get_max_boxes(), 0);

            let mut bytes = Vec::new();
            changed.xfer(&mut XferSave::new(Cursor::new(&mut bytes), 1)).unwrap();
            handle.write().xfer(&mut XferLoad::new(Cursor::new(bytes.as_slice()), 1)).unwrap();

            for owner in [&truck, &peer] {
                assert_eq!(owner.get_max_boxes(), capacity);
                assert_eq!(owner.get_action_delay_for_dock(warehouse), delay);
                assert_eq!(owner.get_warehouse_scan_distance(false), distance);
            }
            assert_eq!(separate.get_max_boxes(), 0);
        }
    }

    #[test]
    fn worker_snapshot_updates_shared_definition_and_not_independent_owner() {
        use crate::object::update::ai_update::worker_ai_update::WorkerAIUpdateModuleData;
        use game_engine::common::thing::module::ModuleDataHandle;

        let mut source_data = WorkerAIUpdateModuleData::default();
        source_data.bored_time = 3.5;
        source_data.center_delay = 12;
        source_data.warehouse_scan_distance = 90.0;
        let source = ModuleDataHandle::new(source_data);
        let target = ModuleDataHandle::new(WorkerAIUpdateModuleData::default());
        let independent = ModuleDataHandle::new(WorkerAIUpdateModuleData::default());
        let mut writer = WorkerAIUpdate::new_with_module_data(source, 1, 0);
        let mut reader = WorkerAIUpdate::new_with_module_data(target.clone(), 2, 0);
        let peer = WorkerAIUpdate::new_with_module_data(target, 3, 0);
        let other = WorkerAIUpdate::new_with_module_data(independent, 4, 0);

        let mut bytes = Vec::new();
        writer.xfer(&mut XferSave::new(Cursor::new(&mut bytes), 1)).unwrap();
        reader.xfer(&mut XferLoad::new(Cursor::new(bytes.as_slice()), 1)).unwrap();

        for worker in [&reader, &peer] {
            assert_eq!(worker.get_bored_time(), 3.5);
            assert_eq!(worker.get_action_delay_for_dock(false), 12);
            assert_eq!(worker.get_warehouse_scan_distance(true), 180.0);
        }
        assert_eq!(other.get_bored_time(), 0.0);
    }

    #[test]
    fn campaign_computer_player_doubles_warehouse_scan_radius() {
        use crate::common::{Coord3D, DefaultThingTemplate, KindOf, Thing};
        use crate::object::Object;
        use crate::object::unit::{UnitAIUpdate, UnitAiComponents};
        use crate::player::{Player, PlayerType};
        use crate::team::Team;
        use std::sync::{Arc, RwLock};

        let _serial = crate::test_sync::lock();
        let common = Arc::new(game_engine::common::common_services::CommonServices::new());
        game_engine::common::common_services::with_common_services(&common, || {
            let stores = crate::system::engine_stores::new_for_world();
            crate::system::engine_stores::with_active_stores(&stores, || {
                // Non-skirmish campaign computer player (PLAYER_COMPUTER, skirmish = false).
                let team = Arc::new(RwLock::new(Team::new("campaign_ai".into(), 33)));
                team.write().unwrap().set_controlling_player_id(Some(0));
                let mut player = Player::new(0);
                player.init_from_dict_defaults();
                player.set_player_type(PlayerType::Computer, false);
                player.set_default_team(Some(team.clone()));
                assert!(!player.is_skirmish_ai());
                assert_eq!(player.get_player_type(), PlayerType::Computer);
                stores
                    .services()
                    .players()
                    .write()
                    .unwrap()
                    .add_player(Arc::new(RwLock::new(player)));

                // Supply truck with scan distance 100 -> computer player gets 200.
                let mut truck_data = SupplyTruckAIUpdateData::default();
                truck_data.warehouse_scan_distance = 100.0;
                let mut truck_tmpl = DefaultThingTemplate::new("CampaignSupplyTruck".to_string());
                truck_tmpl.add_kind_of(KindOf::Vehicle);
                let mut truck = Object::new_test_from_template(301, 100.0, Arc::new(truck_tmpl));
                let _ = truck.set_position(&Coord3D::new(0.0, 0.0, 0.0));
                truck.set_team(Some(team)).unwrap();
                let truck_arc = Arc::new(RwLock::new(truck));
                let truck_ai = SupplyTruckAIUpdate::new(truck_data, 301, 0);
                let components = UnitAiComponents {
                    supply_truck_ai: Some(truck_ai),
                    chinook_ai: None,
                    jet_ai: None,
                    worker_ai: None,
                    dozer_ai: None,
                    #[cfg(feature = "allow_surrender")]
                    pow_truck_ai: None,
                    railed_transport_ai: None,
                    hack_internet_ai: None,
                    assault_transport_ai: None,
                    deliver_payload_ai: None,
                    transport_ai: None,
                    deploy_style_ai: None,
                    wander_ai: None,
                };
                let unit_ai = UnitAIUpdate::new_for_object(301, &truck_arc, components);
                truck_arc
                    .write()
                    .unwrap()
                    .set_ai_update_interface(Some(Arc::new(std::sync::Mutex::new(unit_ai))));
                crate::object::registry::OBJECT_REGISTRY.register_object(301, &truck_arc);

                let mut wh_tmpl = DefaultThingTemplate::new("CampaignWarehouse".to_string());
                wh_tmpl.add_kind_of(KindOf::SupplySource);
                let mut wh = Object::new_test_from_template(302, 100.0, Arc::new(wh_tmpl));
                // Distance 150: beyond 1x (100) but within 2x (200) for PLAYER_COMPUTER!
                let wh_pos = Coord3D::new(150.0, 0.0, 0.0);
                let _ = wh.set_position(&wh_pos);
                let dock_data = crate::object::production::supply_warehouse_dock::SupplyWarehouseDockUpdateData {
                    starting_boxes: 10,
                    delete_when_empty: false,
                    ..Default::default()
                };
                let dock_behavior = crate::object::production::supply_warehouse_dock::SupplyWarehouseDockUpdate::new(
                    dock_data.clone(),
                    302,
                    &wh_pos,
                );
                let dock_handle = game_engine::common::thing::module::ModuleDataHandle::new(dock_data);
                let dock_module = crate::object::production::supply_warehouse_dock::SupplyWarehouseDockUpdateModule::new(
                    dock_behavior,
                    &crate::common::AsciiString::from("SupplyWarehouseDockUpdate"),
                    dock_handle.clone(),
                );
                wh.install_module_for_test(
                    "SupplyWarehouseDockUpdate",
                    Box::new(dock_module),
                    dock_handle,
                    game_engine::common::thing::module::ModuleInterfaceType::UPDATE,
                );
                let wh_arc = Arc::new(RwLock::new(wh));
                crate::object::registry::OBJECT_REGISTRY.register_object(302, &wh_arc);
                crate::player::with_player_mut(0, |player| {
                    player.get_resource_manager_mut().unwrap().add_supply_warehouse(302);
                });

                assert_eq!(
                    crate::resource::find_best_supply_warehouse(301),
                    Some(302),
                    "campaign PLAYER_COMPUTER must get 2x warehouse scan distance even when not skirmish AI"
                );

                // Flip to Human -> 1x scan radius (100), so warehouse at distance 150 is out of range.
                crate::player::with_player_mut(0, |player| {
                    player.set_player_type(PlayerType::Human, false);
                });
                assert_eq!(
                    crate::resource::find_best_supply_warehouse(301),
                    None,
                    "PLAYER_HUMAN must use 1x warehouse scan distance"
                );
            });
        });
    }
}
