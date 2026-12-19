use super::*;
use crate::common::ICoord2D;
use crate::scripting::core::{
    Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
    ScriptActionType, ScriptList,
};
use crate::system::engine_stores::{self, EngineStores, with_active_stores};
use crate::system::map_loader::MapData;
use crate::system::shroud_manager::ShroudState;

fn admitted_world() -> (Arc<EngineStores>, Arc<RwLock<Object>>) {
    admitted_world_with_actor(9191)
}

fn admitted_world_with_actor(id: ObjectID) -> (Arc<EngineStores>, Arc<RwLock<Object>>) {
    let stores = engine_stores::new_for_world();
    let mut map = MapData::new();
    map.width = 10;
    map.height = 10;
    map.heightmap = vec![0; 100];
    map.boundaries = vec![ICoord2D::new(10, 10), ICoord2D::new(5, 5)];
    stores
        .services()
        .terrain()
        .write()
        .unwrap()
        .load_map_data(map);
    stores
        .services()
        .shroud()
        .lock()
        .unwrap()
        .init_shroud_grid(100.0, 100.0);
    let actor = with_active_stores(&stores, || {
        let mut actor = Object::new_test(id, 100.0);
        actor.bind_owner_world_for_test(stores.services());
        actor.set_position(&Coord3D::new(75.0, 25.0, 0.0)).unwrap();
        let actor = Arc::new(RwLock::new(actor));
        stores
            .game_logic_mutex()
            .lock()
            .unwrap()
            .register_object(Arc::clone(&actor))
            .unwrap();
        actor
    });
    (stores, actor)
}

fn boundary(stores: &EngineStores) -> i32 {
    stores
        .services()
        .terrain()
        .read()
        .unwrap()
        .get_active_boundary()
}

#[test]
fn active_boundary_change_notifies_only_the_objects_on_its_map() {
    let _lock = crate::test_sync::lock();
    let (owner, actor) = admitted_world();
    let (peer, same_id) = admitted_world();
    let owner_radar = boundary_radar(owner.services());
    let peer_radar = boundary_radar(peer.services());
    let inside = Coord3D::new(20.0, 20.0, 0.0);
    let clipped = Coord3D::new(95.0, 20.0, 0.0);
    {
        let mut shroud = owner.services().shroud().lock().unwrap();
        shroud.do_shroud_reveal(&inside, 10.0, 1);
        shroud.queue_undo_shroud_reveal(&inside, 10.0, 1, 30, 0);
        shroud.do_shroud_reveal(&clipped, 10.0, 2);
        assert_eq!(shroud.get_shroud_state(0, &inside), ShroudState::Visible);
    }
    let owner_pathfinder = owner.ai().read().unwrap().pathfinder().unwrap();
    let original_ghost = {
        let mut logic = owner.game_logic_mutex().lock().unwrap();
        let blocked = owner_pathfinder.read().unwrap();
        assert!(logic.switch_active_map_boundary(1).is_err());
        assert_eq!(boundary(&owner), 0);
        assert!(!owner_radar.read().unwrap().has_map_extent());
        drop(blocked);
        let ghost_lock = owner.services().w3d_ghost_objects();
        let mut ghosts = ghost_lock.write();
        logic
            .partition_manager_mut()
            .attach_object_ghost(9191, true, &mut ghosts)
            .unwrap()
    };
    let peer_shroud = peer.services().shroud().lock().unwrap().snapshot_state();
    assert!(!actor.read().unwrap().is_off_map());
    assert!(!same_id.read().unwrap().is_off_map());
    with_active_stores(&peer, || {
        let mut logic = owner.game_logic_mutex().lock().unwrap();
        logic.switch_active_map_boundary(1).unwrap();
        assert!(logic.partition_manager().contains_object(9191));
        assert_eq!(
            logic.partition_manager().ghost_link_scene_id(9191),
            Some(original_ghost)
        );
    });
    assert_eq!(boundary(&owner), 1);
    assert_eq!(boundary(&peer), 0);
    assert!(actor.read().unwrap().is_off_map());
    assert!(!same_id.read().unwrap().is_off_map());
    assert_eq!(owner_radar.read().unwrap().map_extent().hi.x, 50.0);
    assert!(!peer_radar.read().unwrap().has_map_extent());
    assert_eq!(
        peer.services().shroud().lock().unwrap().snapshot_state(),
        peer_shroud
    );
    {
        let shroud = owner.services().shroud().lock().unwrap();
        assert_eq!(shroud.get_shroud_state(0, &inside), ShroudState::Explored);
        assert_eq!(shroud.get_shroud_state(1, &clipped), ShroudState::Hidden);
    }
    owner
        .game_logic_mutex()
        .lock()
        .unwrap()
        .switch_active_map_boundary(0)
        .unwrap();
    assert!(!actor.read().unwrap().is_off_map());
}

#[test]
fn authored_boundary_script_uses_the_driving_core_loan() {
    let _lock = crate::test_sync::lock();
    let (owner, actor) = admitted_world();
    let (peer, same_id) = admitted_world();
    owner
        .services()
        .scripts()
        .initialize_engine(owner.services())
        .unwrap();
    let mut action = ScriptAction::new(ScriptActionType::MapSwitchBorder);
    action
        .add_parameter(Parameter::with_int(ParameterType::Boundary, 1))
        .unwrap();
    let mut condition = OrCondition::new();
    condition.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.is_one_shot = true;
    script.condition = Some(Box::new(condition));
    script.action = Some(Box::new(action));
    let mut list = ScriptList::new();
    list.append_script(Box::new(script));
    owner
        .services()
        .scripts()
        .engine()
        .write()
        .unwrap()
        .as_mut()
        .unwrap()
        .set_script_list_for_player(0, Some(Box::new(list)))
        .unwrap();

    with_active_stores(&peer, || {
        owner
            .game_logic_mutex()
            .lock()
            .unwrap()
            .evaluate_scripts()
            .unwrap();
    });
    assert_eq!((boundary(&owner), boundary(&peer)), (1, 0));
    assert!(actor.read().unwrap().is_off_map());
    assert!(!same_id.read().unwrap().is_off_map());
}

#[test]
fn authored_occlusion_script_sets_the_driving_core_while_a_peer_is_published() {
    let _lock = crate::test_sync::lock();
    let owner = engine_stores::new_for_world();
    let peer = engine_stores::new_for_world();
    owner.services().scripts().initialize_engine(owner.services()).unwrap();
    let mut action = ScriptAction::new(ScriptActionType::OptionsSetOcclusionMode);
    action.add_parameter(Parameter::with_int(ParameterType::Boolean, 0)).unwrap();
    let mut condition = OrCondition::new();
    condition.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.is_one_shot = true;
    script.condition = Some(Box::new(condition));
    script.action = Some(Box::new(action));
    let mut list = ScriptList::new();
    list.append_script(Box::new(script));
    owner.services().scripts().engine().write().unwrap().as_mut().unwrap()
        .set_script_list_for_player(0, Some(Box::new(list))).unwrap();

    with_active_stores(&peer, || {
        owner.game_logic_mutex().lock().unwrap().evaluate_scripts().unwrap();
    });
    assert!(!owner.game_logic_mutex().lock().unwrap().get_show_behind_building_markers());
    assert!(peer.game_logic_mutex().lock().unwrap().get_show_behind_building_markers());
}

#[test]
fn terrain_snapshot_rebuilds_the_registered_recipient_boundary() {
    use crate::terrain::TerrainDynamicWaterSnapshotEntry;
    use generals_sim::terrain::{MAX_DYNAMIC_WATER_ENTRIES, WATER_GRID_NAME_CPP};

    let _lock = crate::test_sync::lock();
    let (source, _) = admitted_world();
    let (recipient, actor) = admitted_world();
    let entry = TerrainDynamicWaterSnapshotEntry {
        trigger_id: -1,
        water_name: AsciiString::from(WATER_GRID_NAME_CPP),
        change_per_frame: 0.5,
        target_height: 20.0,
        damage_amount: 5.0,
        current_height: 10.0,
    };
    source
        .game_logic_mutex()
        .lock()
        .unwrap()
        .switch_active_map_boundary(1)
        .unwrap();
    source
        .services()
        .terrain()
        .write()
        .unwrap()
        .restore_dynamic_water_entries(vec![entry.clone()])
        .unwrap();

    let active_boundary = boundary(&source);
    let saved_water = source
        .services()
        .terrain()
        .read()
        .unwrap()
        .snapshot_dynamic_water_entries();
    with_active_stores(&source, || {
        recipient
            .game_logic_mutex()
            .lock()
            .unwrap()
            .switch_active_map_boundary(active_boundary)
            .unwrap();
        recipient
            .services()
            .terrain()
            .write()
            .unwrap()
            .restore_dynamic_water_entries(saved_water)
            .unwrap();
    });
    assert_eq!(boundary(&recipient), 1);
    assert!(actor.read().unwrap().is_off_map());
    let mut terrain = recipient.services().terrain().write().unwrap();
    let error = terrain
        .restore_dynamic_water_entries(vec![entry; MAX_DYNAMIC_WATER_ENTRIES + 1])
        .unwrap_err();
    assert!(error.contains("exceeds max dynamic entries"));
    let restored_water = terrain.snapshot_dynamic_water_entries();
    assert_eq!(restored_water.len(), 1);
    let water = &restored_water[0];
    assert_eq!(water.trigger_id, -1);
    assert_eq!(water.water_name.as_str(), WATER_GRID_NAME_CPP);
    assert_eq!(water.current_height, 10.0);
    assert_eq!(water.target_height, 20.0);
    assert_eq!(water.change_per_frame, 0.5);
    assert_eq!(water.damage_amount, 5.0);
    drop(terrain);
    assert_eq!(boundary(&recipient), 1);
}

#[test]
fn terrain_snapshot_post_process_checks_bridge_objects_in_the_recipient_only() {
    use crate::path::PathfindLayerEnum;

    let _lock = crate::test_sync::lock();
    let (recipient, _) = admitted_world();
    let (peer, _) = admitted_world_with_actor(9192);
    let mut terrain = recipient.services().terrain().write().unwrap();
    for (id, layer) in [
        (9191, PathfindLayerEnum::Bridge1),
        (9192, PathfindLayerEnum::Bridge2),
    ] {
        let info = generals_sim::terrain::BridgeInfo::from_landmark(
            Coord3D::new(30.0, 30.0, 0.0),
            0.0,
            6.0,
            2.0,
            id,
        );
        terrain.prepend_bridge_on_layer(info, AsciiString::from("TestBridge"), layer);
    }
    let logic = recipient.game_logic_mutex().lock().unwrap();
    let removed = with_active_stores(&peer, || {
        terrain.remove_orphaned_bridges(|id| logic.objects.contains_key(&id))
    });
    assert_eq!(removed, [PathfindLayerEnum::Bridge2]);
    let mut ids = Vec::new();
    terrain.for_each_bridge(|bridge| ids.push(bridge.get_bridge_info().bridge_object_id));
    assert_eq!(ids, [9191]);
}
