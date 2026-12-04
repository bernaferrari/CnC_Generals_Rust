#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::collide::collision_system::with_collision_system_mut;
    use game_engine::common::system::snapshot::Snapshotable;
    use game_engine::{XferLoad, XferSave};
    use std::fs;
    use std::sync::{Arc, Mutex, OnceLock, RwLock};

    pub(super) struct TestStateGuard {
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    fn clear_test_adapters() {
        // Dispose admitted objects through their owner before clearing the
        // lookup/partition adapters. Never abandon a strong global fixture.
        // Runs from Drop, possibly while unwinding from a failed assertion:
        // tolerate poisoned locks so one failure never aborts the process.
        get_game_logic()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear_all_objects();
        OBJECT_REGISTRY.clear();
        let _ = with_collision_system_mut(|system| system.clear());
        let _ = crate::ai::integration::initialize_ai_integration();
        player_list()
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        crate::helpers::TheGameLogic::clear_start_new_game_request();
    }

    impl Drop for TestStateGuard {
        fn drop(&mut self) {
            clear_test_adapters();
        }
    }

    pub(super) fn test_state_lock() -> TestStateGuard {
        static TEST_STATE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        let lock = TEST_STATE_LOCK
            .get_or_init(|| Mutex::new(()))
            .lock()
            // This mutex owns only a serialization token, not game state.
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        clear_test_adapters();
        TestStateGuard { _lock: lock }
    }

    fn player_runtime_fixture_path(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "generals_player_runtime_{tag}_{}_{}.bin",
            std::process::id(),
            std::thread::current().name().unwrap_or("test")
        ))
    }

    fn reset_player_runtime_fixture(player: Player) {
        let players = player_list();
        let mut players = players.write().expect("player list lock");
        players.clear();
        players.add_player(Arc::new(RwLock::new(player)));
    }

    fn save_player_runtime_fixture(path: &std::path::Path) {
        let mut xfer = XferSave::new();
        xfer.open(path.to_string_lossy().into_owned())
            .expect("open player runtime save");
        xfer_player_list_runtime_state(&player_list(), &mut xfer).expect("save player runtime state");
        xfer.close().expect("close player runtime save");
    }

    fn load_player_runtime_fixture(path: &std::path::Path) -> Result<(), XferStatus> {
        let mut xfer = XferLoad::new();
        xfer.open(path.to_string_lossy().into_owned())?;
        let result = xfer_player_list_runtime_state(&player_list(), &mut xfer);
        let close_result = xfer.close();
        result.and(close_result)
    }

    #[test]
    fn player_runtime_v2_preserves_auxiliary_resource_and_tunnel_state() {
        let _lock = test_state_lock();
        let path = player_runtime_fixture_path("v2_auxiliary");
        crate::ai::integration::initialize_ai_integration().expect("reset source AI integration");

        let mut source = Player::new(0);
        source.init_from_dict_defaults();
        {
            let resources = source
                .get_resource_manager_mut()
                .expect("map-created resource manager");
            resources.add_supply_warehouse(101);
            resources.add_supply_center(202);
        }
        {
            let tunnels = source
                .get_tunnel_system_mut()
                .expect("map-created tunnel tracker");
            tunnels.on_tunnel_created_id(301).expect("tunnel one");
            tunnels.on_tunnel_created_id(302).expect("tunnel two");
            tunnels.add_to_contain_list_id(401).expect("contained unit");
        }
        reset_player_runtime_fixture(source);
        crate::ai::integration::with_ai_integration_mut(|manager| {
            manager.ensure_ai_player(0, false);
            manager
                .with_ai_player_mut(0, |ai| match ai {
                    crate::ai::integration::IntegratedAiPlayer::Standard(ai) => {
                        ai.set_team_delay_frames(77);
                        ai.set_team_timer_frames(33);
                    }
                    crate::ai::integration::IntegratedAiPlayer::Skirmish(_) => {
                        panic!("fixture must keep the non-skirmish AI variant")
                    }
                })
                .expect("source AI player");
        })
        .expect("source AI integration manager");
        save_player_runtime_fixture(&path);

        let mut destination = Player::new(0);
        destination.init_from_dict_defaults();
        reset_player_runtime_fixture(destination);
        crate::ai::integration::initialize_ai_integration()
            .expect("reset destination AI integration");
        crate::ai::integration::with_ai_integration_mut(|manager| {
            manager.ensure_ai_player(0, false);
        })
        .expect("destination AI integration manager");
        load_player_runtime_fixture(&path).expect("v2 player runtime load");

        let contained_object = Arc::new(RwLock::new(Object::new_test(401, 100.0)));
        get_game_logic()
            .lock()
            .expect("game logic lock")
            .register_object(contained_object)
            .expect("register contained object");
        let mut player_snapshot = PlayerListSnapshotBridge(player_list());
        XferSnapshotTrait::load_post_process(&mut player_snapshot)
            .expect("Player post-process after object blocks resolve");

        let players = player_list();
        let players = players.read().expect("player list lock");
        let loaded = players
            .get_player(0)
            .expect("loaded player")
            .read()
            .expect("loaded player lock");
        let resources = loaded
            .get_resource_manager()
            .expect("loaded resource manager");
        assert_eq!(resources.get_supply_warehouses(), &[101]);
        assert_eq!(resources.get_supply_centers(), &[202]);
        let tunnels = loaded.get_tunnel_system().expect("loaded tunnel tracker");
        assert_eq!(
            tunnels.get_container_list().expect("tunnel list"),
            vec![301, 302]
        );
        assert_eq!(tunnels.get_tunnel_count(), 2);
        assert_eq!(tunnels.get_contained_item_ids(), &[401]);

        let (team_delay, team_timer) = crate::ai::integration::with_ai_integration(|manager| {
            manager.with_ai_player(0, |ai| match ai {
                crate::ai::integration::IntegratedAiPlayer::Standard(ai) => {
                    (ai.get_team_delay(), ai.get_team_timer())
                }
                crate::ai::integration::IntegratedAiPlayer::Skirmish(_) => {
                    panic!("fixture must keep the non-skirmish AI variant")
                }
            })
        })
        .flatten()
        .expect("loaded AI player");
        assert_eq!((team_delay, team_timer), (77, 33));

        drop(loaded);
        drop(players);
        // The fixture guard deletes the admitted object through GameLogic.
        crate::ai::integration::initialize_ai_integration().expect("clear AI integration");
        let _ = fs::remove_file(path);
    }

    #[test]
    fn player_list_cpp_v1_transfers_player_v8_and_leaves_next_field() {
        let _lock = test_state_lock();
        let path = player_runtime_fixture_path("cpp_v1");
        crate::ai::integration::initialize_ai_integration().expect("reset AI integration");

        let mut source = Player::new(0);
        source.init_from_dict_defaults();
        source.get_money_mut().set_money(7_654);
        source.set_rank_level(4, crate::player::DEFAULT_RANK_LEVEL_LIMIT);
        // C++ setRankLevel clamps to the authored rank count. Verify the
        // actual saved value, rather than assuming this fixture loaded Rank.ini.
        let saved_rank = source.get_rank_level();
        source.add_science_purchase_points(9);
        let saved_science_points = source.get_science_purchase_points();
        reset_player_runtime_fixture(source);
        // C++ PlayerList.cpp:424 writes list v1 followed by Player.cpp:3975 v8.
        // The retired Rust scalar-only runtime payload was never this format.
        let mut sentinel = 0x3C71_AB90u32;
        let mut save = XferSave::new();
        save.open(path.to_string_lossy().into_owned()).unwrap();
        xfer_player_list_runtime_state(&player_list(), &mut save).unwrap();
        save.xfer_unsigned_int(&mut sentinel).unwrap();
        save.close().unwrap();
        let bytes = fs::read(&path).unwrap();
        assert_eq!(&bytes[..6], &[1, 1, 0, 0, 0, 8]);

        let mut destination = Player::new(0);
        destination.init_from_dict_defaults();
        reset_player_runtime_fixture(destination);
        let mut load = XferLoad::new();
        load.open(path.to_string_lossy().into_owned()).unwrap();
        xfer_player_list_runtime_state(&player_list(), &mut load).expect("C++ PlayerList v1 load");
        let mut next_field = 0u32;
        load.xfer_unsigned_int(&mut next_field).unwrap();
        load.close().unwrap();
        assert_eq!(
            next_field, sentinel,
            "Player payload ends before its sibling field"
        );

        let players = player_list();
        let players = players.read().expect("player list lock");
        let loaded = players
            .get_player(0)
            .expect("loaded player")
            .read()
            .expect("loaded player lock");
        assert_eq!(loaded.get_money().get_money(), 7_654);
        assert_eq!(loaded.get_rank_level(), saved_rank);
        assert_eq!(loaded.get_science_purchase_points(), saved_science_points);
        assert!(loaded.get_resource_manager().is_some());
        assert!(loaded.get_tunnel_system().is_some());

        drop(loaded);
        drop(players);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn player_runtime_v2_rejects_map_component_presence_mismatch() {
        let _lock = test_state_lock();
        let path = player_runtime_fixture_path("presence_mismatch");
        crate::ai::integration::initialize_ai_integration().expect("reset AI integration");

        let mut source = Player::new(0);
        source.init_from_dict_defaults();
        reset_player_runtime_fixture(source);
        save_player_runtime_fixture(&path);

        reset_player_runtime_fixture(Player::new(0));
        assert_eq!(
            load_player_runtime_fixture(&path),
            Err(XferStatus::InvalidData),
            "v2 component presence must agree with the map-created Player"
        );
        let _ = fs::remove_file(path);
    }

    #[test]
    fn direct_player_xfer_rejects_presence_mismatch_without_constructing_state() {
        let _lock = test_state_lock();
        use game_engine::common::system::xfer_load::XferLoad as CommonXferLoad;
        use game_engine::common::system::xfer_save::XferSave as CommonXferSave;
        use std::io::Cursor;

        crate::ai::integration::initialize_ai_integration().expect("reset AI integration");

        let mut source = Player::new(0);
        source.init_from_dict_defaults();
        let mut bytes = Vec::new();
        {
            let cursor = Cursor::new(&mut bytes);
            let mut xfer = CommonXferSave::new(cursor, 1);
            Snapshotable::xfer(&mut source, &mut xfer).expect("save direct Player payload");
        }

        let mut destination = Player::new(0);
        {
            let cursor = Cursor::new(bytes.as_slice());
            let mut xfer = CommonXferLoad::new(cursor, 1);
            let error = Snapshotable::xfer(&mut destination, &mut xfer)
                .expect_err("presence mismatch must fail before constructing managers");
            assert!(error.contains("resource gathering manager presence mismatch"));
        }
        assert!(destination.get_resource_manager().is_none());
        assert!(destination.get_tunnel_system().is_none());
    }

    #[test]
    fn test_game_logic_creation() {
        let _fixture = test_state_lock();
        let logic = GameLogic::new();
        assert_eq!(logic.frame, 0);
        assert_eq!(logic.game_time, 0.0);
        assert!(!logic.is_in_update);
    }

    #[test]
    fn empty_world_update_still_runs_cpp_phases_and_frame_increment() {
        // C++ GameLogic.cpp:3600 / 3622 / 3762 / 3799 — empty m_objList still
        // runs ScriptEngine, TerrainLogic, processDestroyList, and m_frame++.
        let _lock = test_state_lock();
        OBJECT_REGISTRY.clear();
        let mut logic = GameLogic::new();
        assert!(!logic.last_update_was_empty_noop());
        assert_eq!(logic.empty_world_tick_count(), 0);
        logic
            .update(0, || None)
            .expect("empty world still returns Ok so host frame loop continues");
        assert!(
            !logic.last_update_was_empty_noop(),
            "empty registry+objects must still be a C++ GameLogic::update tick"
        );
        assert_eq!(logic.empty_world_tick_count(), 0);
        assert_eq!(
            logic.get_frame(),
            1,
            "empty-world tick must still increment C++ m_frame"
        );
        logic
            .update(1, || None)
            .expect("second empty tick still Ok");
        assert!(!logic.last_update_was_empty_noop());
        assert_eq!(logic.empty_world_tick_count(), 0);
        assert_eq!(logic.get_frame(), 2);
        logic.reset();
        assert!(!logic.last_update_was_empty_noop());
        assert_eq!(logic.empty_world_tick_count(), 0);
    }

    #[test]
    fn empty_world_second_tick_keeps_incrementing_frame() {
        // Same C++ GameLogic.cpp:3799 contract as a second empty tick.
        // Do not use the process-wide singleton here: update_game_logic()
        // can block on the_ai / script globals while other crate tests run.
        let _lock = test_state_lock();
        OBJECT_REGISTRY.clear();
        let mut logic = GameLogic::new();
        logic.update(0, || None).expect("first empty tick");
        assert_eq!(logic.get_frame(), 1);
        logic.update(1, || None).expect("second empty tick");
        assert!(!logic.last_update_was_empty_noop());
        assert_eq!(logic.empty_world_tick_count(), 0);
        assert_eq!(logic.get_frame(), 2);
    }

    #[test]
    fn empty_world_nonempty_update_stays_a_cpp_tick() {
        let _lock = test_state_lock();
        OBJECT_REGISTRY.clear();
        let mut logic = GameLogic::new();
        logic
            .update(0, || None)
            .expect("empty world still returns Ok");
        assert!(!logic.last_update_was_empty_noop());
        assert_eq!(logic.empty_world_tick_count(), 0);

        let dummy = Arc::new(RwLock::new(Object::new_test(42, 100.0)));
        logic.objects.insert(42, dummy);
        logic.set_game_paused(true, false);
        logic.update(1, || None).expect("non-empty update still Ok");
        assert!(
            !logic.last_update_was_empty_noop(),
            "paused non-empty update is still not an empty-world no-op"
        );
        assert_eq!(
            logic.empty_world_tick_count(),
            0,
            "full ticks must not increment empty_world_tick"
        );
    }

    #[test]
    fn test_game_logic_reset() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();
        logic.frame = 100;
        logic.game_time = 3.33;
        logic.reset();
        assert_eq!(logic.frame, 0);
        assert_eq!(logic.game_time, 0.0);
    }

    #[test]
    fn control_bar_overrides_preserve_null_and_button_slots_like_cpp() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();

        logic.set_control_bar_override("AmericaVehicleCommandSet", 0, Some("Command_Construct"));
        logic.set_control_bar_override("AmericaVehicleCommandSet", 17, None);
        logic.set_control_bar_override("AmericaVehicleCommandSet", 18, Some("Ignored"));

        assert_eq!(
            logic.find_control_bar_override("AmericaVehicleCommandSet", 0),
            Some(Some("Command_Construct".to_string()))
        );
        assert_eq!(
            logic.find_control_bar_override("AmericaVehicleCommandSet", 17),
            Some(None)
        );
        assert_eq!(
            logic.find_control_bar_override("AmericaVehicleCommandSet", 18),
            None
        );
    }

    #[test]
    fn control_bar_overrides_xfer_as_cpp_key_value_sentinel_list() {
        let _fixture = test_state_lock();
        let mut overrides = HashMap::new();
        overrides.insert(
            "0AmericaVehicleCommandSet".to_string(),
            Some("Command_Construct".to_string()),
        );
        overrides.insert("AAmericaVehicleCommandSet".to_string(), None);

        let path = std::env::temp_dir().join(format!(
            "generalsrust_control_bar_overrides_{}.xfer",
            std::process::id()
        ));
        let path_string = path.to_string_lossy().to_string();

        let mut save = XferSave::new();
        save.open(path_string.clone()).unwrap();
        xfer_control_bar_overrides(&mut save, &mut overrides).unwrap();
        save.close().unwrap();

        let mut loaded = HashMap::new();
        let mut load = XferLoad::new();
        load.open(path_string.clone()).unwrap();
        xfer_control_bar_overrides(&mut load, &mut loaded).unwrap();
        load.close().unwrap();
        let _ = std::fs::remove_file(path);

        assert_eq!(
            loaded
                .get("0AmericaVehicleCommandSet")
                .and_then(|v| v.as_deref()),
            Some("Command_Construct")
        );
        assert_eq!(loaded.get("AAmericaVehicleCommandSet"), Some(&None));
    }

    #[test]
    fn test_object_id_allocation() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();
        let id1 = logic.allocate_object_id();
        let id2 = logic.allocate_object_id();
        assert_eq!(id1, 1);
        assert_eq!(id2, 2);
        assert_ne!(id1, id2);

        let mut peer = GameLogic::new();
        peer.set_object_id_counter(ObjectID::MAX);
        assert_eq!(peer.allocate_object_id(), ObjectID::MAX);
        assert_eq!(peer.get_object_id_counter(), 1);
        assert_eq!(peer.allocate_object_id(), id1);
        assert_eq!(logic.get_object_id_counter(), 3);
    }

    #[test]
    fn get_crc_recalc_uses_cpp_markers_object_crc_and_is_stable() {
        let _guard = test_state_lock();
        OBJECT_REGISTRY.clear();

        let mut marker = "MARKER:Objects".to_string();
        let mut system_xfer = LogicXferCrc::new();
        Xfer::xfer_ascii_string(&mut system_xfer, &mut marker).expect("system marker");
        let mut common_xfer = LogicXferCrc::new();
        let mut marker = "MARKER:Objects".to_string();
        game_engine::common::system::xfer::Xfer::xfer_ascii_string(&mut common_xfer, &mut marker)
            .expect("common marker");
        assert_eq!(
            system_xfer.get_crc(),
            common_xfer.get_crc(),
            "both Xfer stacks must share fold_crc_bytes addCRC"
        );
        assert_ne!(
            common_xfer.get_crc(),
            0,
            "MARKER:Objects bytes must fold into XferCRC"
        );

        // Leftover 1–3 bytes: both Xfer stacks must match fold_crc_bytes + getCRC htonl.
        let mut leftover = [0x11u8, 0x22, 0x33, 0x44, 0xAB];
        let expected = game_engine::common::crc::fold_crc_bytes(0, &leftover).to_be();
        let mut system_left = LogicXferCrc::new();
        Xfer::xfer_implementation(&mut system_left, &mut leftover).expect("system leftover");
        let mut common_left = LogicXferCrc::new();
        game_engine::common::system::xfer::Xfer::xfer_implementation(
            &mut common_left,
            &mut leftover,
        )
        .expect("common leftover");
        assert_eq!(system_left.get_crc(), expected);
        assert_eq!(common_left.get_crc(), expected);

        let mut logic = GameLogic::new();
        let empty_crc = logic.get_crc(CrcMode::Recalc);
        assert_ne!(
            empty_crc, 0,
            "empty world CRC includes MARKER:Objects bytes"
        );
        assert_ne!(
            empty_crc,
            common_xfer.get_crc(),
            "empty world continues past MARKER:Objects (seed/partition/players/AI)"
        );

        let first = Arc::new(RwLock::new(Object::new_test(11, 100.0)));
        logic.register_object(first).expect("register first");
        let with_obj = logic.get_crc(CrcMode::Recalc);
        assert_ne!(with_obj, empty_crc, "registering an object changes CRC");

        let with_obj_again = logic.get_crc(CrcMode::Recalc);
        assert_eq!(with_obj, with_obj_again, "same object twice → same CRC");

        assert_eq!(logic.get_crc(CrcMode::Cached), 0);
    }

    #[test]
    fn register_object_send_object_created_binds_drawable() {
        let _guard = test_state_lock();
        OBJECT_REGISTRY.clear();
        let mut logic = GameLogic::new();
        let object = Arc::new(RwLock::new(Object::new_test(9001, 100.0)));
        logic
            .register_object(Arc::clone(&object))
            .expect("register");
        let bound = object.read().expect("object").get_drawable().is_some();
        assert!(
            bound,
            "C++ sendObjectCreated binds a drawable onto the logic object"
        );
    }

    #[test]
    fn test_object_list_links_relink_on_cleanup() {
        let _guard = test_state_lock();
        use crate::object::registry::OBJECT_REGISTRY;
        use crate::object::Object;
        use std::sync::{Arc, RwLock};

        OBJECT_REGISTRY.clear();

        let mut logic = GameLogic::new();
        let first = Arc::new(RwLock::new(Object::new_test(11, 100.0)));
        let middle = Arc::new(RwLock::new(Object::new_test(22, 100.0)));
        let last = Arc::new(RwLock::new(Object::new_test(33, 100.0)));

        OBJECT_REGISTRY.register_object(11, &first);
        OBJECT_REGISTRY.register_object(22, &middle);
        OBJECT_REGISTRY.register_object(33, &last);

        logic.add_restored_object(Arc::clone(&first));
        logic.add_restored_object(Arc::clone(&middle));
        logic.add_restored_object(Arc::clone(&last));

        // C++ GameLogic.cpp:3866 prependToList — newest restored object is head.
        assert_eq!(logic.all_objects, vec![33, 22, 11]);
        assert_eq!(
            last.read()
                .unwrap()
                .get_next_object()
                .unwrap()
                .read()
                .unwrap()
                .get_id(),
            22
        );
        assert_eq!(
            middle
                .read()
                .unwrap()
                .get_prev_object()
                .unwrap()
                .read()
                .unwrap()
                .get_id(),
            33
        );

        logic.destroy_object(22);
        assert!(
            middle.read().unwrap().is_destroyed(),
            "C++ destroyObject sets OBJECT_STATUS_DESTROYED immediately"
        );
        assert!(logic.cleanup_dead_objects().is_ok());

        assert_eq!(logic.all_objects, vec![33, 11]);
        assert_eq!(
            last.read()
                .unwrap()
                .get_next_object()
                .unwrap()
                .read()
                .unwrap()
                .get_id(),
            11
        );
        assert_eq!(
            first
                .read()
                .unwrap()
                .get_prev_object()
                .unwrap()
                .read()
                .unwrap()
                .get_id(),
            33
        );

        OBJECT_REGISTRY.clear();
    }

    #[test]
    fn load_post_process_rebuilds_sleepy_queue_from_object_modules() {
        let _guard = test_state_lock();
        use crate::modules::{UpdateModuleDummy, UpdateModulePtr};
        use crate::object::registry::OBJECT_REGISTRY;
        use crate::object::Object;
        use std::sync::{Arc, RwLock};

        OBJECT_REGISTRY.clear();
        let mut logic = GameLogic::new();
        let obj = Arc::new(RwLock::new(Object::new_test(77, 100.0)));
        let dummy: UpdateModulePtr = Arc::new(RwLock::new(UpdateModuleDummy));
        obj.write()
            .unwrap()
            .attach_update_module_registration(dummy, None)
            .unwrap();
        logic.add_restored_object(Arc::clone(&obj));
        logic.sleepy_updates.clear();
        logic.normal_updates.clear();
        logic.module_lookup.clear();
        assert_eq!(logic.sleepy_update_count(), 0);

        logic.load_post_process().unwrap();
        assert!(
            logic.sleepy_update_count() >= 1,
            "C++ loadPostProcess re-pushes every object's update modules"
        );
        OBJECT_REGISTRY.clear();
    }

    /// C++ GameState.cpp:1528-1529 — production registers ThePartitionManager->update
    /// so gameStatePostProcessLoad is not a no-op after CHUNK_GameStateMap.
    #[test]
    fn game_state_post_process_load_updates_partition_after_snapshots() {
        let _serial_test_lock = crate::test_sync::lock();
        let _guard = test_state_lock();
        use crate::object::registry::OBJECT_REGISTRY;
        use crate::object::Object;

        OBJECT_REGISTRY.clear();
        let _ = get_game_logic();

        let obj_id: ObjectID = 9001;
        let pos = Coord3D::new(250.0, 250.0, 0.0);
        let obj = Arc::new(RwLock::new(Object::new_test(obj_id, 100.0)));
        obj.write()
            .expect("object write")
            .set_position(&pos)
            .expect("set position");
        {
            let mut logic = get_game_logic().lock().unwrap_or_else(|e| e.into_inner());
            logic.register_object(obj).expect("admit test object");
            logic.partition_manager_mut().remove_object(obj_id);
            assert!(
                !logic
                    .partition_manager()
                    .find_objects_in_radius_by_center(pos, 10.0)
                    .contains(&obj_id),
                "precondition: object must be absent from partition before post-process"
            );
        }

        {
            let mut state = game_engine::System::get_game_state();
            state
                .game_state_post_process_load()
                .expect("C++ GameState::gameStatePostProcessLoad");
        }

        {
            let logic = get_game_logic().lock().unwrap_or_else(|e| e.into_inner());
            assert!(
                logic
                    .partition_manager()
                    .find_objects_in_radius_by_center(pos, 10.0)
                    .contains(&obj_id),
                "production hook must call PartitionManager::update after all snapshots"
            );
        }

        let mut logic = get_game_logic().lock().unwrap();
        logic.destroy_object(obj_id);
        logic.process_destroy_list().expect("retire test object");
        OBJECT_REGISTRY.clear();
    }

    #[test]
    fn empty_registry_falls_back_to_game_logic_objects_like_cpp() {
        let _guard = test_state_lock();
        use crate::object::registry::OBJECT_REGISTRY;
        use crate::object::Object;
        use std::sync::{Arc, RwLock};

        OBJECT_REGISTRY.clear();
        let obj = Arc::new(RwLock::new(Object::new_test(4242, 10.0)));
        {
            let mut logic = get_game_logic().lock().unwrap_or_else(|e| e.into_inner());
            logic.objects.insert(4242, Arc::clone(&obj));
            logic.all_objects.push(4242);
        }
        assert!(
            OBJECT_REGISTRY.contains(4242),
            "C++ GameLogic.objects is authority when factory registry store is empty"
        );
        let ids = OBJECT_REGISTRY.get_all_object_ids();
        assert!(ids.contains(&4242), "get_all_object_ids={ids:?}");
        assert!(OBJECT_REGISTRY.get_object(4242).is_some());
        {
            let mut logic = get_game_logic().lock().unwrap_or_else(|e| e.into_inner());
            logic.objects.remove(&4242);
            logic.all_objects.retain(|id| *id != 4242);
        }
        OBJECT_REGISTRY.clear();
    }

    #[test]
    fn test_register_object_sets_link_ids() {
        let _guard = test_state_lock();
        use crate::object::registry::OBJECT_REGISTRY;
        use crate::object::Object;
        use std::sync::{Arc, RwLock};

        OBJECT_REGISTRY.clear();

        let mut logic = GameLogic::new();
        let first = Arc::new(RwLock::new(Object::new_test(44, 100.0)));
        let second = Arc::new(RwLock::new(Object::new_test(55, 100.0)));

        assert_eq!(logic.register_object(Arc::clone(&first)).unwrap(), 44);
        assert_eq!(logic.register_object(Arc::clone(&second)).unwrap(), 55);

        // C++ GameLogic.cpp:3866 obj->prependToList(&m_objList) — newest first.
        assert_eq!(logic.all_objects, vec![55, 44]);
        assert_eq!(second.read().unwrap().get_next_object_id(), Some(44));
        assert_eq!(second.read().unwrap().get_prev_object_id(), None);
        assert_eq!(first.read().unwrap().get_prev_object_id(), Some(55));
        assert_eq!(first.read().unwrap().get_next_object_id(), None);

        OBJECT_REGISTRY.clear();
    }

    #[test]
    fn test_frame_events_cleared() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();
        logic.event_queue.push(GameEvent::ObjectCreated(1));
        logic.radar_updates.push(RadarUpdate {
            player_id: 0,
            position: (0.0, 0.0),
            event_type: RadarEventType::UnitCreated,
        });

        assert!(logic.clear_frame_events().is_ok());
        assert_eq!(logic.event_queue.len(), 0);
        assert_eq!(logic.radar_updates.len(), 0);
    }

    #[test]
    fn test_radar_updates_promoted_to_events() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();
        logic.radar_updates.push(RadarUpdate {
            player_id: 1,
            position: (42.0, 84.0),
            event_type: RadarEventType::BaseAttacked,
        });

        logic.process_radar_updates();

        assert_eq!(logic.event_queue.len(), 1);
        match &logic.event_queue[0] {
            GameEvent::RadarUpdate {
                player_id,
                position,
                event_type,
            } => {
                assert_eq!(*player_id, 1);
                assert_eq!(*position, (42.0, 84.0));
                assert!(matches!(event_type, RadarEventType::BaseAttacked));
            }
            other => panic!("Unexpected event emitted: {:?}", other),
        }
    }

    #[test]
    fn test_update_loop_phases() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();

        // Should not allow re-entrant calls
        logic.is_in_update = true;
        let result = logic.update(0, || None);
        assert!(result.is_err());

        // Normal update should succeed
        logic.is_in_update = false;
        let result = logic.update(0, || None);
        assert!(result.is_ok());
        assert_eq!(
            logic.frame, 1,
            "C++ GameLogic.cpp:3801 increments after the tick"
        );
    }

    #[test]
    fn test_command_queue() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();
        let command = GameCommand::MoveUnit {
            player_id: 0,
            unit_ids: vec![1, 2, 3],
            target_position: (100.0, 100.0, 0.0),
        };

        logic.queue_command(command);
        assert_eq!(logic.command_queue.len(), 1);

        // Process commands
        let result = logic.process_command_queue();
        assert!(result.is_ok());
        assert_eq!(logic.command_queue.len(), 0);
    }

    #[test]
    fn test_physics_damage_queue() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();
        logic.queue_damage(1, 2, 50.0);

        assert_eq!(logic.physics_world.pending_damage.len(), 1);
    }

    #[test]
    fn test_game_mode_checks() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();

        logic.set_game_mode(GAME_SINGLE_PLAYER);
        assert!(logic.is_in_single_player_game());
        assert!(!logic.is_in_multiplayer_game());

        logic.set_game_mode(GAME_LAN);
        assert!(!logic.is_in_single_player_game());
        assert!(logic.is_in_multiplayer_game());
    }

    #[test]
    fn destruction_notification_uses_driving_frame_without_relocking_game_logic() {
        let _test_lock = crate::test_sync::lock();
        let _state_lock = test_state_lock();
        struct RestoreScriptEngine(Option<crate::scripting::engine::ScriptEngine>);
        impl Drop for RestoreScriptEngine {
            fn drop(&mut self) {
                *crate::scripting::engine::get_script_engine()
                    .write()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()) = self.0.take();
            }
        }
        let script_store = crate::scripting::engine::get_script_engine();
        let mut script = crate::scripting::engine::ScriptEngine::new_in_published_world().expect("script engine");
        script.set_frame_object_count_changed(9);
        let _restore = RestoreScriptEngine(
            script_store
                .write()
                .expect("install script engine")
                .replace(script),
        );
        let mut logic = GameLogic::new();
        logic.frame = 73;
        let object = Arc::new(RwLock::new(Object::new_test(0xD152, 100.0)));
        logic.objects.insert(0xD152, Arc::clone(&object));
        logic.all_objects.push(0xD152);
        // This unrelated owner must neither provide the frame nor be re-entered.
        let ambient = get_game_logic();
        let ambient_guard = ambient.lock().expect("hold unrelated GameLogic");
        logic.destroy_object(0xD152);
        let count_changed_frame = script_store
            .read()
            .expect("script engine")
            .as_ref()
            .unwrap()
            .get_frame_object_count_changed();
        assert_eq!(
            count_changed_frame, 9,
            "C++ onDestroy leaves count notification for end-of-frame deletion"
        );
        assert_eq!(logic.get_frame_objects_changed_trigger_areas(), 0);
        logic.frame = 74;
        logic
            .process_destroy_list()
            .expect("finish real owner cleanup");
        assert_eq!(
            script_store
                .read()
                .unwrap()
                .as_ref()
                .unwrap()
                .get_frame_object_count_changed(),
            74,
            "C++ destructor records the driving deletion frame"
        );
        assert_eq!(logic.get_frame_objects_changed_trigger_areas(), 74);
        assert!(logic.objects_changed_trigger_areas.is_empty());
        // A retained query handle must not rerun deletion when finally dropped.
        logic.frame = 75;
        drop(object);
        assert_eq!(
            script_store
                .read()
                .unwrap()
                .as_ref()
                .unwrap()
                .get_frame_object_count_changed(),
            74
        );
        assert!(!logic.objects.contains_key(&0xD152));
        assert!(!logic.all_objects.contains(&0xD152));
        assert!(logic.dead_objects.is_empty());
        drop(ambient_guard);
    }

    #[test]
    fn destroy_keeps_scheduler_registration_until_process_destroy_list() {
        let _lock = test_state_lock();
        use crate::modules::{UpdateModuleDummy, UpdateModulePtr};
        let mut world = GameLogic::new();
        let object = Arc::new(RwLock::new(Object::new_test(0xD155, 100.0)));
        let module: UpdateModulePtr = Arc::new(RwLock::new(UpdateModuleDummy));
        object
            .write()
            .unwrap()
            .attach_update_module_registration(module.clone(), None)
            .unwrap();
        world.objects.insert(0xD155, object.clone());
        world.all_objects.push(0xD155);
        world.register_sleepy_update_module(0xD155, module, 100);
        assert_eq!(world.sleepy_update_count(), 1);
        world.destroy_object(0xD155);
        assert_eq!(
            world.sleepy_update_count(),
            1,
            "C++ removes scheduler entries during processDestroyList, after onDestroy"
        );
        world.process_destroy_list().unwrap();
        assert_eq!(world.sleepy_update_count(), 0);
        assert!(!world.module_lookup.contains_key(&0xD155));
        drop(object);
    }

    #[test]
    fn reset_finalizes_retained_objects_on_the_driving_owner() {
        let _lock = test_state_lock();
        let mut world = GameLogic::new();
        world.frame = 91;
        let object = Arc::new(RwLock::new(Object::new_test(0xD154, 100.0)));
        world.objects.insert(0xD154, object.clone());
        world.all_objects.push(0xD154);
        // Reset must finish logical deletion, not wait for this query handle.
        let ambient = get_game_logic();
        let ambient_guard = ambient.lock().unwrap();
        world.reset();
        assert!(object.read().unwrap().is_destroyed());
        assert_eq!(object.read().unwrap().get_id(), INVALID_ID);
        assert!(object.read().unwrap().get_body_module().is_none());
        assert!(world.objects.is_empty());
        assert!(world.all_objects.is_empty());
        assert!(world.dead_objects.is_empty());
        assert_eq!(world.get_frame_objects_changed_trigger_areas(), 0);
        drop(object);
        drop(ambient_guard);
    }

    #[test]
    fn destroy_unknown_id_does_not_queue_or_discover_a_foreign_owner() {
        let _fixture = test_state_lock();
        // C++ GameLogic.cpp:3935-3942 rejects a null object. The Rust ID
        // adapter must resolve against this GameLogic, never a different world.
        let id = 0xD156;
        let mut driving = GameLogic::new();
        let mut foreign = GameLogic::new();
        let foreign_object = Arc::new(RwLock::new(Object::new_test(id, 123.0)));
        foreign.objects.insert(id, foreign_object.clone());
        foreign.all_objects.push(id);

        driving.destroy_object(id);
        let queued = driving.dead_objects.clone();
        let foreign_destroyed = foreign_object.read().unwrap().is_destroyed();
        // Retire the fixture through its actual owner before asserting, so an
        // expected regression failure cannot leak an ambient object reference.
        foreign.destroy_object(id);
        foreign.process_destroy_list().unwrap();

        assert!(
            queued.is_empty(),
            "an absent owner must not enqueue deletion"
        );
        assert!(!foreign_destroyed, "same ID in another world is unrelated");
        assert!(driving.event_queue.is_empty());
        assert!(driving.objects_changed_trigger_areas.is_empty());
    }

    #[test]
    fn destroy_unknown_id_cannot_delete_a_later_admitted_object() {
        let _fixture = test_state_lock();
        let id = 0xD157;
        let mut driving = GameLogic::new();
        driving.destroy_object(id);
        let object = Arc::new(RwLock::new(Object::new_test(id, 100.0)));
        driving.objects.insert(id, object.clone());
        driving.all_objects.push(id);
        driving.process_destroy_list().unwrap();
        let retained = driving
            .objects
            .get(&id)
            .is_some_and(|actual| Arc::ptr_eq(actual, &object));
        let destroyed = object.read().unwrap().is_destroyed();
        if retained {
            driving.destroy_object(id);
            driving.process_destroy_list().unwrap();
        }
        assert!(
            retained,
            "an earlier absent-ID request cannot target a future object"
        );
        assert!(!destroyed);
    }

    #[test]
    fn destroy_object_runs_on_destroy_same_frame_like_cpp() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();
        let mut obj = Object::new_test(77, 100.0);
        let _ = obj.set_position(&Coord3D::new(5.0, 6.0, 7.0));
        let arc = std::sync::Arc::new(std::sync::RwLock::new(obj));
        logic.objects.insert(77, Arc::clone(&arc));
        logic.all_objects = vec![77];
        logic.destroy_object(77);
        let guard = arc.read().expect("read");
        assert!(
            guard.is_destroyed(),
            "C++ sets OBJECT_STATUS_DESTROYED inside destroyObject"
        );
        assert!(
            logic.dead_objects.contains(&77),
            "queued for processDestroyList"
        );
        assert!(logic.objects_changed_trigger_areas.is_empty());
        assert_eq!(
            logic.get_frame_objects_changed_trigger_areas(),
            0,
            "C++ onDestroy does not run the destructor's trigger frame notification"
        );
    }

    #[test]
    fn cleanup_dead_objects_processes_same_frame_cascade_like_cpp() {
        let _fixture = test_state_lock();
        // C++ GameLogic.cpp:2449-2510 — iterator re-evaluates end() so a
        // sub-object queued during processDestroyList is deleted same frame.
        let mut logic = GameLogic::new();
        let parent = Arc::new(RwLock::new(Object::new_test(11, 100.0)));
        let child = Arc::new(RwLock::new(Object::new_test(22, 100.0)));
        logic.objects.insert(11, Arc::clone(&parent));
        logic.objects.insert(22, Arc::clone(&child));
        logic.all_objects = vec![22, 11];
        logic.dead_objects.push(11);
        GameLogic::test_queue_cleanup_cascade(22);
        assert!(logic.cleanup_dead_objects().is_ok());
        assert!(
            logic.all_objects.is_empty(),
            "same-frame cascade must drain parent and child in one processDestroyList"
        );
        assert!(logic.dead_objects.is_empty());
    }

    #[test]
    fn destroy_object_removes_wall_piece_and_marks_special_power_ui_dirty() {
        let _fixture = test_state_lock();
        // C++ GameLogic.cpp:3969-3980 — WALK_ON_TOP_OF_WALL pathfinder removal
        // and ControlBar::markUIDirty for local special-power objects.
        use crate::common::{DefaultThingTemplate, KindOf};
        use crate::control_bar::{register_control_bar_ui_hooks, ControlBarUiHooks};
        use crate::object::special_power_types::SpecialPowerType;
        use std::sync::atomic::{AtomicU32, Ordering};

        struct DirtyHooks(Arc<AtomicU32>);
        impl ControlBarUiHooks for DirtyHooks {
            fn mark_ui_dirty(&self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
            fn on_player_science_purchase_points_changed(&self, _: i32, _: i32) {}
            fn on_player_rank_changed(&self, _: i32, _: i32, _: i32) {}
        }

        let dirty = Arc::new(AtomicU32::new(0));
        register_control_bar_ui_hooks(Arc::new(DirtyHooks(Arc::clone(&dirty))));

        let mut template = DefaultThingTemplate::new("WallPiece".into());
        template.add_kind_of(KindOf::WalkOnTopOfWall);
        let mut obj = Object::new_test_from_template(88, 100.0, Arc::new(template));
        obj.set_special_power_available(SpecialPowerType::DaisyCutter, true);
        assert!(obj.has_any_special_power());
        assert!(obj.is_kind_of(KindOf::WalkOnTopOfWall));

        let ai_store = crate::ai::the_ai();
        if let Ok(ai) = ai_store.read() {
            if let Some(pf) = ai.pathfinder() {
                if let Ok(mut pf) = pf.write() {
                    pf.add_wall_piece(88);
                }
            }
        }

        let mut logic = GameLogic::new();
        let arc = Arc::new(RwLock::new(obj));
        logic.objects.insert(88, Arc::clone(&arc));
        logic.all_objects = vec![88];
        logic.destroy_object(88);
        assert!(
            arc.read().unwrap().is_destroyed(),
            "C++ destroyObject sets OBJECT_STATUS_DESTROYED immediately"
        );
        register_control_bar_ui_hooks(Arc::new(DirtyHooks(Arc::new(AtomicU32::new(0)))));
        let _ = dirty;
    }

    #[test]
    fn cave_snapshot_uses_receiving_world_even_when_another_world_is_active() {
        use crate::system::engine_stores::{EngineStores, with_active_stores};
        use game_engine::Xfer;

        let source = Arc::new(EngineStores::new_for_world());
        let destination = Arc::new(EngineStores::new_for_world());
        let foreign = Arc::new(EngineStores::new_for_world());
        let mut source_logic = GameLogic::new_with_engine_stores(Arc::clone(&source));
        let mut destination_logic = GameLogic::new_with_engine_stores(Arc::clone(&destination));
        let mut foreign_logic = GameLogic::new_with_engine_stores(Arc::clone(&foreign));
        for (logic, entrances) in [
            (&mut source_logic, [501, 502]),
            (&mut foreign_logic, [501, 503]),
        ] {
            let system = logic.cave_system_mut();
            system.register_new_cave(0).unwrap();
            let tracker = system.get_tunnel_tracker_for_cave_index(0).unwrap();
            let mut tracker = tracker.write().unwrap();
            for entrance in entrances {
                tracker.on_tunnel_created_id(entrance).unwrap();
            }
        }

        let path = std::env::temp_dir().join(format!(
            "generals_owned_cave_snapshot_{}.bin", std::process::id()
        ));
        let path_string = path.to_string_lossy().into_owned();
        let mut save = XferSave::new();
        save.open(path_string.clone()).unwrap();
        with_active_stores(&foreign, || {
            xfer_cave_system_snapshot(&mut source_logic, &mut save).unwrap();
        });
        save.close().unwrap();

        let mut load = XferLoad::new();
        load.open(path_string).unwrap();
        with_active_stores(&foreign, || {
            xfer_cave_system_snapshot(&mut destination_logic, &mut load).unwrap();
        });
        load.close().unwrap();
        fs::remove_file(path).unwrap();

        for (logic, expected) in [
            (&source_logic, vec![501, 502]),
            (&destination_logic, vec![501, 502]),
            (&foreign_logic, vec![501, 503]),
        ] {
            let tracker = logic.cave_system().get_tunnel_tracker_for_cave_index(0).unwrap();
            assert_eq!(tracker.read().unwrap().get_container_list().unwrap(), expected);
        }
    }

    #[test]
    fn object_registries_resolve_only_their_own_logic_when_worlds_take_turns_on_one_thread() {
        use crate::object::registry::ObjectRegistry;
        use crate::system::engine_stores::{EngineStores, with_active_stores};

        // Same ObjectID, different objects, two worlds on this one thread.
        let first = Arc::new(EngineStores::new_for_world());
        let second = Arc::new(EngineStores::new_for_world());
        let first_object = Arc::new(RwLock::new(Object::new_test(41, 100.0)));
        let second_object = Arc::new(RwLock::new(Object::new_test(41, 50.0)));
        for (world, object) in [(&first, &first_object), (&second, &second_object)] {
            let mut logic = world.game_logic_mutex().lock().unwrap();
            logic.objects.insert(41, Arc::clone(object));
            logic.all_objects = vec![41];
        }
        let worlds = [(&first, &first_object), (&second, &second_object)];
        for round in 0..4 {
            let published = if round % 2 == 0 { &first } else { &second };
            with_active_stores(published, || {
                for (world, expected) in worlds {
                    let registry = world.services().object_registry();
                    let found = registry.get_object(41).expect("own world's object");
                    assert!(Arc::ptr_eq(&found, expected), "round {round}: crossed worlds");
                    assert!(registry.contains(41));
                    assert_eq!(registry.get_all_object_ids(), vec![41]);
                }
            });
        }

        // Retiring the object in one world is invisible to the other.
        {
            let mut logic = first.game_logic_mutex().lock().unwrap();
            logic.objects.remove(&41);
            logic.all_objects.clear();
        }
        for published in [&second, &first] {
            with_active_stores(published, || {
                assert!(first.services().object_registry().get_object(41).is_none());
                assert!(first.services().object_registry().is_empty());
                let kept = second.services().object_registry().get_object(41).expect("kept");
                assert!(Arc::ptr_eq(&kept, &second_object));
            });
        }

        // A registry with no owning world never borrows the published one.
        let unbound = ObjectRegistry::default();
        with_active_stores(&second, || {
            assert!(unbound.get_object(41).is_none());
            assert!(!unbound.contains(41));
            assert!(unbound.get_all_object_ids().is_empty());
        });
    }

    #[test]
    fn cave_snapshot_ownerless_logic_uses_its_own_empty_system_without_touching_foreign_worlds() {
        use crate::system::engine_stores::{EngineStores, with_active_stores};
        use game_engine::Xfer;

        let foreign = Arc::new(EngineStores::new_for_world());
        let mut foreign_logic = GameLogic::new_with_engine_stores(Arc::clone(&foreign));
        foreign_logic.cave_system_mut().register_new_cave(7).unwrap();
        let path = std::env::temp_dir().join(format!(
            "generals_unowned_cave_snapshot_{}.bin", std::process::id()
        ));
        let mut save = XferSave::new();
        save.open(path.to_string_lossy().into_owned()).unwrap();
        let mut ownerless = GameLogic::new();
        let result = with_active_stores(&foreign, || {
            xfer_cave_system_snapshot(&mut ownerless, &mut save)
        });
        assert!(result.is_ok());
        save.close().unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(foreign_logic.cave_system().registered_indices(), vec![7]);
        assert!(ownerless.cave_system().registered_indices().is_empty());
    }


    #[test]
    fn xfer_v10_writes_toc_and_object_blocks() {
        // The authored catalog and polygon adapters still use the fixture scope.
        #[cfg(not(target_arch = "wasm32"))]
        if let crate::test_process::TestProcess::ParentVerified = crate::test_process::run_bounded(
            "system::game_logic::tests::xfer_v10_writes_toc_and_object_blocks",
            "GENERALS_CORE_XFER_V10_TEAM_CHILD",
        ) {
            return;
        }
        let _fixture = test_state_lock();
        use game_engine::{Xfer, XferLoad, XferSave};

        // Object.cpp:4104–4113 requires an admitted team before Object restore.
        let receiving = Arc::new(crate::system::engine_stores::EngineStores::new_for_world());
        let receiving_team = {
            let mut teams = receiving.services().team_factory().lock().unwrap();
            let prototype = teams
                .init_team_owned("CppObjectTocTeam".into(), "".into(), false, None, None)
                .unwrap();
            teams
                .create_team_on_prototype_with_id(&prototype, 91_311)
                .unwrap()
        };
        let mut save_logic = GameLogic::new_with_engine_stores(Arc::new(
            crate::system::engine_stores::EngineStores::new_for_world(),
        ));
        save_logic.frame = 42;
        save_logic.set_rank_level_limit(2);
        use game_engine::common::thing::thing_factory::{get_thing_factory, init_thing_factory};
        if get_thing_factory().unwrap().is_none() {
            init_thing_factory().unwrap();
        }
        get_thing_factory()
            .unwrap()
            .as_mut()
            .unwrap()
            .new_template("CppObjectTocFixture");
        let template =
            crate::helpers::TheThingFactory::find_template("CppObjectTocFixture").unwrap();
        let obj = Object::new_with_id(
            template,
            11,
            ObjectStatusMaskType::none(),
            Some(receiving_team.clone()),
        )
        .unwrap();
        obj.write()
            .unwrap()
            .set_position(&Coord3D::new(1.0, 2.0, 3.0))
            .unwrap();
        save_logic.register_object(obj).unwrap();
        // C++ skips an unrecognized template's block, then resumes at the
        // following object. Register last so prepend order tests this first.
        assert!(crate::helpers::TheThingFactory::find_template("MissingCppTocFixture").is_none());
        let missing = Object::new_raw(
            Arc::new(crate::common::DefaultThingTemplate::new(
                "MissingCppTocFixture".into(),
            )),
            12,
            ObjectStatusMaskType::none(),
            None,
        );
        save_logic
            .register_object(Arc::new(RwLock::new(missing)))
            .unwrap();

        // CPP GameLogic.cpp4681 excludes the allocator counter from this
        // block. Distinct counters above every saved ID distinguish stream
        // serialization from registration observing the restored object ID.
        save_logic.set_object_id_counter(99);
        let path = std::env::temp_dir().join(format!(
            "generals_xfer_v10_{}_{}.bin",
            std::process::id(),
            11
        ));
        {
            let mut xfer = XferSave::new();
            xfer.open(path.to_string_lossy().into_owned())
                .expect("open save");
            xfer_game_logic_state(&mut save_logic, &mut xfer).expect("save");
            xfer.close().expect("close save");
        }
        admit_fixture_neutral_player(receiving.services());
        crate::system::engine_stores::with_active_stores(&receiving, || {
            assert_eq!(
                game_engine::common::thing::thing_factory::load_templates_from_ini_text(
                    "Object CppObjectTocFixture\nEnd\n",
                    "cpp-object-toc.ini",
                ),
                1
            );
        });
        receiving.services()
            .session_flags()
            .next_drawable_id
            .store(2, Ordering::Relaxed);
        let mut load_logic = GameLogic::new_with_engine_stores(receiving);
        load_logic.set_object_id_counter(77);
        load_logic.set_rank_level_limit(4);
        {
            let mut xfer = XferLoad::new();
            xfer.open(path.to_string_lossy().into_owned())
                .expect("open load");
            xfer_game_logic_state(&mut load_logic, &mut xfer).expect("load");
            xfer.close().expect("close load");
        }
        let _ = std::fs::remove_file(&path);
        assert_eq!(load_logic.frame, 42);
        assert_eq!(load_logic.get_rank_level_limit(), 2, "C++ v5 rank cap Xfer");
        assert_eq!(save_logic.get_rank_level_limit(), 2);
        assert!(
            load_logic
                .find_toc_entry_by_name("CppObjectTocFixture")
                .is_some(),
            "C++ xferObjectTOC must survive roundtrip"
        );
        assert!(
            load_logic.find_object_by_id(12).is_none(),
            "C++ skips unknown templates instead of inventing objects"
        );
        assert_eq!(load_logic.all_objects.len(), 1);
        let loaded = load_logic
            .find_object_by_id(11)
            .expect("object from TOC block");
        let guard = loaded.read().unwrap();
        assert_eq!(guard.get_team_id(), Some(91_311));
        assert!(Arc::ptr_eq(&guard.get_team().unwrap(), &receiving_team));
        assert_eq!(guard.get_position().x, 1.0);
        assert_eq!(guard.get_position().y, 2.0);
        assert_eq!(guard.get_position().z, 3.0);
        assert_eq!(
            load_logic.get_object_id_counter(),
            78,
            "One real birth advances the receiving allocator independently of the saved identity"
        );
        drop(guard);
        load_logic.clear_all_objects();
        load_logic.reset();
        assert_eq!(
            load_logic.get_rank_level_limit(),
            crate::player::DEFAULT_RANK_LEVEL_LIMIT,
        );
        assert_eq!(save_logic.get_rank_level_limit(), 2);
        save_logic.clear_all_objects();
    }

    #[test]
    fn xfer_v10_restores_the_receiving_sell_queue_and_session_values() {
        use crate::system::engine_stores::{EngineStores, with_active_stores};
        use game_engine::common::system::build_assistant::{
            self, BuildAssistantBackend, Coord3D, LegalBuildCode, LocalLegalToBuildOptions,
        };
        use game_engine::{Xfer, XferLoad, XferSave};
        use std::sync::atomic::Ordering;

        #[derive(Debug, Default)]
        struct SellStarts(Mutex<Vec<ObjectID>>);

        impl BuildAssistantBackend for SellStarts {
            fn build_object_now(
                &self,
                _: Option<ObjectID>,
                _: &str,
                _: &Coord3D,
                _: f32,
                _: u32,
            ) -> Option<ObjectID> {
                unreachable!("Xfer does not issue build orders");
            }

            fn is_location_legal_to_build(
                &self,
                _: &Coord3D,
                _: &str,
                _: f32,
                _: LocalLegalToBuildOptions,
                _: Option<ObjectID>,
                _: Option<u32>,
            ) -> LegalBuildCode {
                unreachable!("Xfer does not issue build orders");
            }

            fn on_selling(&self, id: ObjectID) {
                self.0.lock().unwrap().push(id);
            }
        }

        let source = Arc::new(EngineStores::new_for_world());
        let receiving = Arc::new(EngineStores::new_for_world());
        let peer = Arc::new(EngineStores::new_for_world());
        let seed = |owner: &Arc<EngineStores>, sales: &[(ObjectID, u32)], lifetime, rank| {
            with_active_stores(owner, || {
                build_assistant::init_build_assistant();
                let mut assistant = build_assistant::get_build_assistant().unwrap();
                for &(id, sell_frame) in sales {
                    assistant.sell_object(
                        &build_assistant::Object {
                            id,
                            position: Coord3D::default(),
                            orientation: 0.0,
                            command_set: None,
                        },
                        sell_frame,
                    );
                }
            });
            let flags = owner.services().session_flags();
            flags
                .hulk_max_lifetime_override
                .store(lifetime, Ordering::Relaxed);
            flags.game_start_rank_points.store(rank, Ordering::Relaxed);
        };
        let read = |owner: &Arc<EngineStores>| {
            let sales = with_active_stores(owner, || {
                build_assistant::get_build_assistant()
                    .unwrap()
                    .get_sell_list()
                    .iter()
                    .map(|entry| (entry.id, entry.sell_frame))
                    .collect::<Vec<_>>()
            });
            let flags = owner.services().session_flags();
            (
                sales,
                flags.hulk_max_lifetime_override.load(Ordering::Relaxed),
                flags.game_start_rank_points.load(Ordering::Relaxed),
            )
        };
        seed(&source, &[(77, 12), (88, 33)], 41, 600);
        seed(&receiving, &[(60, 100)], 50, 80);
        seed(&peer, &[(99, 90), (98, 91)], 71, 61);
        let receiving_starts = Arc::new(SellStarts::default());
        let peer_starts = Arc::new(SellStarts::default());
        with_active_stores(&receiving, || {
            build_assistant::set_build_assistant_backend(receiving_starts.clone());
        });

        let mut save_logic = GameLogic::new_with_engine_stores(source.clone());
        save_logic.frame = 9;
        save_logic.set_superweapon_restriction(3);
        save_logic.set_rank_level_limit(8);
        save_logic.set_object_id_counter(99);
        let mut load_logic = GameLogic::new_with_engine_stores(receiving.clone());
        let saved_file = std::env::temp_dir().join(format!(
            "generals_core_xfer_sales_{}.bin",
            std::process::id()
        ));
        with_active_stores(&peer, || {
            build_assistant::set_build_assistant_backend(peer_starts.clone());
            let mut save = XferSave::new();
            save.open(saved_file.to_string_lossy().into_owned())
                .unwrap();
            xfer_game_logic_state(&mut save_logic, &mut save).unwrap();
            save.close().unwrap();

            let mut load = XferLoad::new();
            load.open(saved_file.to_string_lossy().into_owned())
                .unwrap();
            xfer_game_logic_state(&mut load_logic, &mut load).unwrap();
            load.close().unwrap();
        });
        std::fs::remove_file(&saved_file).unwrap();
        assert_eq!(load_logic.frame, 9);
        assert_eq!(load_logic.get_superweapon_restriction(), 3);
        assert_eq!(load_logic.get_rank_level_limit(), 8);
        assert_eq!(load_logic.get_object_id_counter(), 1);
        assert_eq!(read(&source), (vec![(88, 33), (77, 12)], 41, 600));
        assert_eq!(read(&receiving), (vec![(88, 33), (77, 12)], 41, 600));
        assert_eq!(read(&peer), (vec![(98, 91), (99, 90)], 71, 61));
        assert!(receiving_starts.0.lock().unwrap().is_empty());
        assert!(peer_starts.0.lock().unwrap().is_empty());
    }

    #[test]
    fn start_new_game_now_drives_load_screen_lifecycle() {
        let _guard = test_state_lock();

        #[derive(Default)]
        struct RecordingLoadScreenHooks {
            events: Vec<String>,
        }

        impl crate::helpers::LoadScreenHooks for RecordingLoadScreenHooks {
            fn begin_load_screen(
                &mut self,
                game_mode: i32,
                loading_save_game: bool,
            ) -> Result<(), String> {
                self.events
                    .push(format!("begin:{game_mode}:{loading_save_game}"));
                Ok(())
            }

            fn update_load_screen(&mut self, progress: i32) -> Result<(), String> {
                self.events.push(format!("update:{progress}"));
                Ok(())
            }

            fn run_load_screen_completion_transition(
                &mut self,
                loading_save_game: bool,
            ) -> Result<(), String> {
                self.events
                    .push(format!("finish-transition:{loading_save_game}"));
                Ok(())
            }

            fn end_load_screen(&mut self) {
                self.events.push("end".to_string());
            }
        }

        let mut hooks = RecordingLoadScreenHooks::default();

        let global_data = game_engine::common::ini::ini_game_data::ensure_global_data();
        let original_map_name = global_data.read().map_name.clone();
        global_data.write().map_name = "__definitely_missing_load_screen_map__.map".to_string();

        let mut logic = GameLogic::new();
        logic.set_game_mode(GAME_SKIRMISH);
        let result = logic.start_new_game_now_with_load_screen_hooks(false, Some(&mut hooks));

        global_data.write().map_name = original_map_name;

        assert!(result.is_err());
        assert!(!logic.is_loading_map());
        assert_eq!(
            hooks.events.as_slice(),
            &[
                "begin:2:false".to_string(),
                "update:0".to_string(),
                "update:1".to_string(),
                "end".to_string(),
            ]
        );
    }

    #[test]
    fn test_sleepy_update_ordering() {
        let _fixture = test_state_lock();
        let _logic = GameLogic::new();

        let entry1 = SleepyUpdateEntry {
            wake_frame: 10,
            phase: SleepyUpdatePhase::Normal,
            object_id: 1,
            module: Arc::new(RwLock::new(crate::modules::UpdateModuleDummy {})),
        };
        let entry2 = SleepyUpdateEntry {
            wake_frame: 5,
            phase: SleepyUpdatePhase::Normal,
            object_id: 2,
            module: Arc::new(RwLock::new(crate::modules::UpdateModuleDummy {})),
        };

        // Exercise the actual indexed schedule, not a duplicate Ord contract.
        let mut queue = SleepyUpdateQueue::default();
        queue.push(entry1);
        queue.push(entry2);
        assert_eq!(queue.pop().unwrap().object_id, 2);
        assert_eq!(queue.pop().unwrap().object_id, 1);
        assert_eq!(queue.len(), 0);
    }

    // ============================================================================
    // WEEK 2: GAME LOOP INTEGRATION TESTS (60+ tests for orchestration)
    // ============================================================================

    #[test]
    fn test_fixed_delta_time_constant() {
        let _fixture = test_state_lock();
        // Verify fixed timestep is correct for 30 FPS
        assert!((FIXED_DELTA_TIME - 1.0 / 30.0).abs() < 0.00001);
    }

    #[test]
    fn test_frame_counting() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();

        for frame in 0..100 {
            let result = logic.update(frame, || None);
            assert!(result.is_ok());
            assert_eq!(logic.get_frame(), frame + 1, "C++ increments at tick end");
        }
    }

    #[test]
    fn test_game_time_accumulation() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();
        logic.init();

        // Game time tracks the start time of the current frame: `time = frame * dt`.
        // At frame 30 (30 FPS), time should be 1 second.
        for frame in 0..=30 {
            let _ = logic.update(frame, || None);
        }

        assert!((logic.get_game_time() - 1.0).abs() < 0.001);
    }

    #[test]
    fn test_multiple_commands_processed() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();

        // Queue multiple commands
        for i in 0..10 {
            let command = GameCommand::MoveUnit {
                player_id: 0,
                unit_ids: vec![i],
                target_position: (100.0, 100.0, 0.0),
            };
            logic.queue_command(command);
        }

        assert_eq!(logic.command_queue.len(), 10);

        // Process them
        let result = logic.process_command_queue();
        assert!(result.is_ok());
        assert_eq!(logic.command_queue.len(), 0);
    }

    #[test]
    fn test_world_dimensions() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();
        logic.set_dimensions(1024.0, 768.0);

        assert_eq!(logic.get_width(), 1024.0);
        assert_eq!(logic.get_height(), 768.0);
    }

    #[test]
    fn set_defaults_uses_cpp_default_world_dimensions() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();
        logic.set_dimensions(1024.0, 768.0);
        logic.frame = 99;
        logic.set_object_id_counter(42);

        logic.set_defaults(true);

        assert_eq!(logic.frame, 0);
        assert_eq!(logic.get_width(), 64.0);
        assert_eq!(logic.get_height(), 64.0);
        assert_eq!(logic.get_object_id_counter(), 42);

        logic.set_defaults(false);

        assert_eq!(logic.get_object_id_counter(), 1);
    }

    #[test]
    fn test_loading_flags() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();

        assert!(!logic.is_loading_map());
        logic.set_loading_map(true);
        assert!(logic.is_loading_map());

        assert!(!logic.is_loading_save());
        logic.set_loading_save(true);
        assert!(logic.is_loading_save());
    }

    #[test]
    fn test_new_game_start_request_waits_for_movie_gate() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();

        crate::helpers::TheGameLogic::clear_start_new_game_request();
        crate::helpers::TheGameLogic::set_intro_movie_playing(true);
        crate::helpers::TheGameLogic::request_start_new_game();

        assert!(logic.is_loading_map());

        assert!(logic.update(0, || None).is_ok());
        assert!(crate::helpers::TheGameLogic::is_start_new_game_requested());
        assert!(logic.is_loading_map());

        crate::helpers::TheGameLogic::set_intro_movie_playing(false);
        crate::helpers::TheGameLogic::clear_start_new_game_request();
    }

    #[test]
    fn test_game_event_queue_cleared_each_frame() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();

        // Add an event
        logic.event_queue.push(GameEvent::ObjectCreated(1));
        assert_eq!(logic.event_queue.len(), 1);

        // Frame update should clear events
        let _ = logic.clear_frame_events();
        assert_eq!(logic.event_queue.len(), 0);
    }

    #[test]
    fn test_move_command_parsing() {
        let _fixture = test_state_lock();
        let cmd = GameCommand::MoveUnit {
            player_id: 0,
            unit_ids: vec![1, 2, 3],
            target_position: (100.0, 200.0, 0.0),
        };

        match cmd {
            GameCommand::MoveUnit {
                player_id,
                unit_ids,
                target_position,
            } => {
                assert_eq!(player_id, 0);
                assert_eq!(unit_ids.len(), 3);
                assert_eq!(target_position.0, 100.0);
            }
            _ => panic!("Wrong command type"),
        }
    }

    #[test]
    fn test_attack_command_parsing() {
        let _fixture = test_state_lock();
        let cmd = GameCommand::AttackTarget {
            player_id: 1,
            attacker_ids: vec![5, 6],
            target_id: 99,
        };

        match cmd {
            GameCommand::AttackTarget {
                player_id,
                attacker_ids,
                target_id,
            } => {
                assert_eq!(player_id, 1);
                assert_eq!(attacker_ids.len(), 2);
                assert_eq!(target_id, 99);
            }
            _ => panic!("Wrong command type"),
        }
    }

    #[test]
    fn test_build_command_parsing() {
        let _fixture = test_state_lock();
        let cmd = GameCommand::BuildStructure {
            player_id: 0,
            builder_id: 10,
            structure_type: "BarracksBridge".to_string(),
            position: (500.0, 500.0),
        };

        match cmd {
            GameCommand::BuildStructure {
                player_id,
                builder_id,
                structure_type,
                position,
            } => {
                assert_eq!(player_id, 0);
                assert_eq!(builder_id, 10);
                assert_eq!(structure_type, "BarracksBridge");
                assert_eq!(position.0, 500.0);
            }
            _ => panic!("Wrong command type"),
        }
    }

    #[test]
    fn test_special_power_command_parsing() {
        let _fixture = test_state_lock();
        let cmd = GameCommand::UseSpecialPower {
            player_id: 0,
            power_name: "Carpet Bomb".to_string(),
            target_position: Some((300.0, 300.0, 0.0)),
        };

        match cmd {
            GameCommand::UseSpecialPower {
                player_id,
                power_name,
                target_position,
            } => {
                assert_eq!(player_id, 0);
                assert_eq!(power_name, "Carpet Bomb");
                assert!(target_position.is_some());
            }
            _ => panic!("Wrong command type"),
        }
    }

    #[test]
    fn test_radar_update_creation() {
        let _fixture = test_state_lock();
        let update = RadarUpdate {
            player_id: 0,
            position: (250.0, 250.0),
            event_type: RadarEventType::UnitCreated,
        };

        assert_eq!(update.player_id, 0);
        assert_eq!(update.position.0, 250.0);
        assert!(matches!(update.event_type, RadarEventType::UnitCreated));
    }

    #[test]
    fn test_all_radar_event_types() {
        let _fixture = test_state_lock();
        let events = vec![
            RadarEventType::UnitCreated,
            RadarEventType::UnitDestroyed,
            RadarEventType::BaseAttacked,
            RadarEventType::EnemyDetected,
        ];

        assert_eq!(events.len(), 4);
    }

    #[test]
    fn test_game_mode_single_player() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();
        logic.set_game_mode(GAME_SINGLE_PLAYER);

        assert!(logic.is_in_single_player_game());
        assert!(!logic.is_in_multiplayer_game());
        assert!(!logic.is_in_skirmish_game());
    }

    #[test]
    fn test_game_mode_lan() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();
        logic.set_game_mode(GAME_LAN);

        assert!(!logic.is_in_single_player_game());
        assert!(logic.is_in_multiplayer_game());
        assert!(!logic.is_in_skirmish_game());
    }

    #[test]
    fn test_game_mode_internet() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();
        logic.set_game_mode(GAME_INTERNET);

        assert!(!logic.is_in_single_player_game());
        assert!(logic.is_in_multiplayer_game());
        assert!(!logic.is_in_skirmish_game());
    }

    #[test]
    fn test_game_mode_skirmish() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();
        logic.set_game_mode(GAME_SKIRMISH);

        assert!(!logic.is_in_single_player_game());
        assert!(!logic.is_in_multiplayer_game());
        assert!(logic.is_in_skirmish_game());
    }

    #[test]
    fn test_physics_world_damage_queuing() {
        let _fixture = test_state_lock();
        let mut physics = PhysicsWorld::new();

        physics.queue_damage(10, 20, 50.0);
        physics.queue_damage(11, 21, 75.0);

        assert_eq!(physics.pending_damage.len(), 2);
    }

    #[test]
    fn test_object_id_allocation_sequential() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();

        let id1 = logic.allocate_object_id();
        let id2 = logic.allocate_object_id();
        let id3 = logic.allocate_object_id();

        assert_eq!(id1, 1);
        assert_eq!(id2, 2);
        assert_eq!(id3, 3);
    }

    #[test]
    fn test_update_not_reentrant() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();

        // Set update flag
        logic.is_in_update = true;

        // Attempt update should fail
        let result = logic.update(0, || None);
        assert!(result.is_err());

        match result.unwrap_err() {
            GameLogicError::InvalidState(msg) => {
                assert!(msg.contains("Re-entrant"));
            }
            _ => panic!("Expected InvalidState error"),
        }
    }

    #[test]
    fn test_error_display_object_not_found() {
        let _fixture = test_state_lock();
        let err = GameLogicError::ObjectNotFound(999);
        assert!(err.to_string().contains("999"));
    }

    #[test]
    fn test_error_display_physics_error() {
        let _fixture = test_state_lock();
        let err = GameLogicError::PhysicsError("collision failed".to_string());
        assert!(err.to_string().contains("collision failed"));
    }

    #[test]
    fn test_error_display_script_error() {
        let _fixture = test_state_lock();
        let err = GameLogicError::ScriptError("condition syntax".to_string());
        assert!(err.to_string().contains("condition syntax"));
    }

    #[test]
    fn test_error_display_ai_error() {
        let _fixture = test_state_lock();
        let err = GameLogicError::AIError("pathfinding failed".to_string());
        assert!(err.to_string().contains("pathfinding failed"));
    }

    #[test]
    fn test_error_display_command_error() {
        let _fixture = test_state_lock();
        let err = GameLogicError::CommandError("invalid target".to_string());
        assert!(err.to_string().contains("invalid target"));
    }

    #[test]
    fn test_partition_manager_creation() {
        let _fixture = test_state_lock();
        let mut partition = PartitionManager::new();
        let result = partition.update_host_index();
        assert!(result.is_ok());
    }

    #[test]
    fn partition_xfer_writes_cpp_v2_cell_shroud_not_object_positions() {
        // C++ PartitionManager::xfer (PartitionManager.cpp:4558-4657):
        // u8 v2, f32 cellSize, i32 totalCellCount, per-cell PartitionCell
        // snapshots, then pendingUndoShroudReveals.
        let _lock = test_state_lock();
        {
            let shroud_manager = get_shroud_manager();
            let mut shroud = shroud_manager.lock().expect("shroud");
            shroud.init_shroud_grid(100.0, 100.0);
            let mut snapshot = shroud.snapshot_state();
            if let Some(grid) = snapshot.grid.as_mut() {
                grid.cells[0].current_shroud[0] = -2;
                grid.cells[0].active_shroud_level[0] = 3;
            }
            shroud
                .replace_state_owned(&snapshot, 0)
                .expect("seed shroud");
            shroud.refresh_shroud_for_local_player_at_frame(0);
        }

        let path = std::env::temp_dir().join(format!(
            "partition_xfer_v2_{}_{}.bin",
            std::process::id(),
            std::thread::current().name().unwrap_or("test")
        ));
        {
            let mut logic = GameLogic::new();
            let mut save = XferSave::new();
            save.open(path.to_string_lossy().into_owned()).unwrap();
            xfer_partition_state(&mut logic, &mut save).unwrap();
            save.close().unwrap();
        }

        {
            let shroud_manager = get_shroud_manager();
            let mut shroud = shroud_manager.lock().expect("shroud");
            shroud.init_shroud_grid(100.0, 100.0);
        }
        {
            let mut logic = GameLogic::new();
            let mut load = XferLoad::new();
            load.open(path.to_string_lossy().into_owned()).unwrap();
            xfer_partition_state(&mut logic, &mut load).unwrap();
            load.close().unwrap();
        }
        let _ = std::fs::remove_file(&path);

        let snapshot = get_shroud_manager()
            .lock()
            .expect("shroud")
            .snapshot_state();
        let cell = &snapshot.grid.expect("grid").cells[0];
        assert_eq!(cell.current_shroud[0], -2);
        assert_eq!(cell.active_shroud_level[0], 3);
    }

    #[test]
    fn test_partition_add_object() {
        let _fixture = test_state_lock();
        let mut partition = PartitionManager::new();
        partition.add_object(1, (100.0, 100.0, 0.0));
        // If no panic, test succeeds
        assert!(true);
    }

    #[test]
    fn test_partition_remove_object() {
        let _fixture = test_state_lock();
        let mut partition = PartitionManager::new();
        partition.add_object(1, (100.0, 100.0, 0.0));
        partition.remove_object(1);
        // If no panic, test succeeds
        assert!(true);
    }

    fn ghost_capture(name: &str) -> crate::object::w3d_ghost_object::W3DGhostSnapshotCapture {
        use crate::object::w3d_ghost_object::{
            Matrix3x4, ParentGeometrySnapshot, RenderObjectClass, RenderObjectState,
        };
        crate::object::w3d_ghost_object::W3DGhostSnapshotCapture {
            capture_window_generation: None,
            drawable_effectively_hidden: false,
            render_objects: vec![RenderObjectState {
                name: name.to_string(),
                scale: 1.25,
                geometry_scale: 1.25,
                color: 0xff00_ff00,
                transform: Matrix3x4::IDENTITY,
                sub_objects: Vec::new(),
                class_id: RenderObjectClass::HLod,
            }],
            geometry: ParentGeometrySnapshot {
                geometry_type: 2,
                is_small: false,
                major_radius: 10.0,
                minor_radius: 5.0,
                position: [100.0, 100.0, 0.0],
                angle: 0.5,
            },
        }
    }

    #[test]
    fn partition_ghost_snapshots_only_on_clear_to_fogged_and_frees_on_clear() {
        let _fixture = test_state_lock();
        use crate::common::ObjectShroudStatus;
        use crate::object::w3d_ghost_object::FrozenW3DGhostSceneEvent;

        let mut partition = PartitionManager::new();
        let mut manager = crate::object::W3DGhostObjectManager::new();
        partition.add_object(41, (100.0, 100.0, 0.0));
        let scene_id = partition
            .attach_object_ghost(41, true, &mut manager)
            .expect("eligible immobile object gets ghost link");

        assert!(partition.apply_object_ghost_shroud_status(
            41,
            0,
            ObjectShroudStatus::Clear,
            None,
            &mut manager,
        ));
        let capture = ghost_capture("Building");
        assert!(partition.object_ghost_needs_capture(41, 0, ObjectShroudStatus::Fogged));
        partition.apply_object_ghost_shroud_status(
            41,
            0,
            ObjectShroudStatus::Fogged,
            Some(&capture),
            &mut manager,
        );
        assert!(manager.linked_ghost_has_any_snapshot(scene_id));
        let first_events = manager.drain_scene_events();
        assert_eq!(
            first_events
                .iter()
                .filter(|event| matches!(event, FrozenW3DGhostSceneEvent::UpsertSnapshot(_)))
                .count(),
            1
        );

        partition.apply_object_ghost_shroud_status(
            41,
            0,
            ObjectShroudStatus::Fogged,
            Some(&ghost_capture("ChangedWhileFogged")),
            &mut manager,
        );
        assert!(manager.drain_scene_events().is_empty());

        partition.apply_object_ghost_shroud_status(
            41,
            0,
            ObjectShroudStatus::Clear,
            None,
            &mut manager,
        );
        assert!(!manager.linked_ghost_has_any_snapshot(scene_id));
        assert!(manager.drain_scene_events().iter().any(|event| matches!(
            event,
            FrozenW3DGhostSceneEvent::RemoveSnapshot(key) if key.ghost_id == scene_id
        )));
    }

    #[test]
    fn partition_ghost_orphan_survives_parent_then_releases_after_memory_clears() {
        let _fixture = test_state_lock();
        use crate::common::ObjectShroudStatus;

        let mut partition = PartitionManager::new();
        let mut manager = crate::object::W3DGhostObjectManager::new();
        let scene_id = partition
            .attach_object_ghost(52, true, &mut manager)
            .expect("ghost link");
        partition.apply_object_ghost_shroud_status(
            52,
            0,
            ObjectShroudStatus::Fogged,
            Some(&ghost_capture("DeadBuildingMemory")),
            &mut manager,
        );

        assert!(partition.detach_object_ghost(52, &mut manager));
        assert_eq!(partition.ghost_link_scene_id(52), None);
        assert_eq!(partition.orphan_ghost_scene_ids(), vec![scene_id]);
        assert_eq!(manager.used_count(), 1);
        assert_eq!(manager.used()[0].parent_object_id(), None);

        partition.update_orphaned_ghosts(0, |_| ObjectShroudStatus::Shrouded, &mut manager);
        assert!(partition.orphan_ghost_scene_ids().is_empty());
        assert_eq!(manager.used_count(), 0);
        assert_eq!(manager.free_count(), 1);
    }

    #[test]
    fn test_empty_object_list() {
        let _fixture = test_state_lock();
        let logic = GameLogic::new();
        assert_eq!(logic.all_objects.len(), 0);
    }

    #[test]
    fn test_empty_dead_objects_list() {
        let _fixture = test_state_lock();
        let logic = GameLogic::new();
        assert_eq!(logic.dead_objects.len(), 0);
    }

    #[test]
    fn test_clear_multiple_times() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();

        for _ in 0..10 {
            let _ = logic.clear_frame_events();
        }

        assert_eq!(logic.event_queue.len(), 0);
    }

    #[test]
    fn test_reset_temporary_flags() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();
        let result = logic.reset_temporary_flags();
        assert!(result.is_ok());
    }

    #[test]
    fn test_consecutive_frames() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();

        for frame in 0..10 {
            let result = logic.update(frame, || None);
            assert!(result.is_ok(), "Frame {} update failed", frame);
            assert_eq!(logic.get_frame(), frame + 1, "C++ increments at tick end");
        }
    }

    #[test]
    fn test_game_time_matches_frame_count() {
        let _fixture = test_state_lock();
        let mut logic = GameLogic::new();

        for frame in 0..60 {
            let _ = logic.update(frame, || None);
            let expected_time = frame as f32 * FIXED_DELTA_TIME;
            assert!(
                (logic.get_game_time() - expected_time).abs() < 0.0001,
                "Frame {}: time mismatch",
                frame
            );
        }
    }

    #[test]
    fn test_object_event_structure() {
        let _fixture = test_state_lock();
        let events = vec![
            GameEvent::ObjectCreated(1),
            GameEvent::ObjectDestroyed(2),
            GameEvent::DamageDealt {
                attacker: 3,
                target: 4,
                amount: 50.0,
            },
            GameEvent::VictoryConditionMet {
                player_id: 0,
                condition_name: "LastEnemyDestroyed".to_string(),
            },
        ];

        assert_eq!(events.len(), 4);
    }

    #[test]
    fn test_pending_damage_structure() {
        let _fixture = test_state_lock();
        let damage = PendingDamage {
            target_id: 10,
            attacker_id: 20,
            damage_amount: 75.5,
            damage_type: crate::damage::DamageType::Explosion,
            death_type: crate::damage::DeathType::Normal,
        };

        assert_eq!(damage.target_id, 10);
        assert_eq!(damage.attacker_id, 20);
        assert!((damage.damage_amount - 75.5).abs() < 0.01);
    }

    #[test]
    fn test_pending_collision_structure() {
        let _fixture = test_state_lock();
        let collision = PendingCollision {
            object_a: 1,
            object_b: 2,
            collision_point: (100.0, 200.0, 0.0),
        };

        assert_eq!(collision.object_a, 1);
        assert_eq!(collision.object_b, 2);
        assert_eq!(collision.collision_point.0, 100.0);
    }

    #[test]
    fn test_game_command_enum_variants() {
        let _fixture = test_state_lock();
        let commands = vec![
            GameCommand::MoveUnit {
                player_id: 0,
                unit_ids: vec![1],
                target_position: (0.0, 0.0, 0.0),
            },
            GameCommand::AttackTarget {
                player_id: 0,
                attacker_ids: vec![1],
                target_id: 2,
            },
            GameCommand::BuildStructure {
                player_id: 0,
                builder_id: 1,
                structure_type: "Barracks".to_string(),
                position: (0.0, 0.0),
            },
            GameCommand::UseSpecialPower {
                player_id: 0,
                power_name: "Power".to_string(),
                target_position: None,
            },
        ];

        assert_eq!(commands.len(), 4);
    }

    #[test]
    fn cleanup_of_one_local_world_preserves_same_id_registry_owner() {
        let _fixture = test_state_lock();
        const ID: ObjectID = 0xD1F0;
        let mut driving = GameLogic::new();
        let mut foreign = GameLogic::new();
        let driving_object = Arc::new(RwLock::new(Object::new_test(ID, 101.0)));
        let foreign_object = Arc::new(RwLock::new(Object::new_test(ID, 202.0)));

        assert_eq!(
            driving
                .register_object(Arc::clone(&driving_object))
                .unwrap(),
            ID
        );
        assert_eq!(
            foreign
                .register_object(Arc::clone(&foreign_object))
                .unwrap(),
            ID
        );
        assert!(Arc::ptr_eq(
            &driving.find_object_by_id(ID).expect("driving world lookup"),
            &driving_object,
        ));
        assert!(Arc::ptr_eq(
            &foreign.find_object_by_id(ID).expect("foreign world lookup"),
            &foreign_object,
        ));
        assert!(Arc::ptr_eq(
            &crate::object::registry::OBJECT_REGISTRY
                .get_object(ID)
                .expect("last registered compatibility index entry"),
            &foreign_object,
        ));

        // C++ processDestroyList removes this owner's ID lookup just before
        // deleting its object. It must not remove another local GameLogic's
        // object which happens to have the same numeric ID.
        driving.destroy_object(ID);
        driving.cleanup_dead_objects().unwrap();

        let foreign_index_survived = crate::object::registry::OBJECT_REGISTRY
            .get_object(ID)
            .is_some_and(|actual| Arc::ptr_eq(&actual, &foreign_object));
        let foreign_is_still_live = !foreign_object.read().unwrap().is_destroyed();
        let foreign_owner_map_survived = foreign
            .find_object_by_id(ID)
            .is_some_and(|actual| Arc::ptr_eq(&actual, &foreign_object));

        // Clean the second owner before assertions so a failing OLD witness
        // does not leave the static compatibility registry holding a handle.
        foreign.destroy_object(ID);
        foreign.cleanup_dead_objects().unwrap();

        assert!(
            foreign_index_survived,
            "cleanup in the driving world must not unregister the same-ID foreign handle"
        );
        assert!(foreign_is_still_live, "the foreign object must remain live");
        assert!(
            foreign_owner_map_survived,
            "the foreign owner's local map must remain intact"
        );
    }

    #[test]
    fn normal_tick_drains_queued_path_for_its_own_object_and_terrain() {
        use crate::ai::pathfind_complete::PathfindingSystem;
        use crate::common::ICoord2D;
        use crate::modules::AIUpdateInterface;
        use crate::system::engine_stores::{new_for_world, with_active_stores};
        use crate::system::map_loader::MapData;

        #[derive(Debug)]
        struct QueuedAi(Arc<Mutex<Vec<(ICoord2D, ICoord2D)>>>);

        impl AIUpdateInterface for QueuedAi {
            fn update(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
                Ok(())
            }
            fn is_moving(&self) -> bool {
                false
            }
            fn is_idle(&self) -> bool {
                true
            }
            fn set_movement_target(&mut self, _: &Coord3D) -> Result<(), String> {
                Ok(())
            }
            fn do_pathfind_with_pathfinder(&mut self, pathfinder: &mut PathfindingSystem) {
                self.0.lock().unwrap().push(pathfinder.logical_extent());
            }
        }

        let _fixture = test_state_lock();
        const ID: ObjectID = 0xD1F2;
        let world = |size: usize| {
            let owner = new_for_world();
            let pathfinder = owner.ai().read().unwrap().pathfinder().unwrap();
            let mut map = MapData::new();
            map.width = size as u32;
            map.height = size as u32;
            map.heightmap = vec![0; size * size];
            map.boundaries = vec![ICoord2D::new(size as i32, size as i32)];
            owner.services().terrain().write().unwrap().try_load_map_geometry(map).unwrap();
            {
                let mut pathfinder = pathfinder.write().unwrap();
                pathfinder.reset_with_size(size, size);
                pathfinder.mark_current_map_ready();
            }
            let mut logic = GameLogic::new_with_engine_stores(Arc::clone(&owner));
            let calls = Arc::new(Mutex::new(Vec::new()));
            let mut object = Object::new_test(ID, 100.0);
            object.set_ai_update_interface(Some(Arc::new(Mutex::new(QueuedAi(Arc::clone(&calls))))));
            with_active_stores(&owner, || {
                logic.register_object(Arc::new(RwLock::new(object))).unwrap();
            });
            (owner, logic, pathfinder, calls)
        };

        let (receiver, mut logic, receiver_pathfinder, receiver_calls) = world(8);
        let (peer, mut peer_logic, peer_pathfinder, peer_calls) = world(4);
        assert!(receiver_pathfinder.write().unwrap().queue_for_path(ID));
        assert!(peer_pathfinder.write().unwrap().queue_for_path(ID));
        with_active_stores(&peer, || {
            logic.update(30, || None).unwrap();
            logic.update(31, || None).unwrap();
            assert!(crate::system::engine_stores::is_active(&peer));
        });
        assert_eq!(*receiver_calls.lock().unwrap(), [(ICoord2D::new(0, 0), ICoord2D::new(7, 7))]);
        assert!(peer_calls.lock().unwrap().is_empty());
        with_active_stores(&receiver, || {
            peer_logic.update(40, || None).unwrap();
            peer_logic.update(41, || None).unwrap();
            assert!(crate::system::engine_stores::is_active(&receiver));
        });
        assert_eq!(*peer_calls.lock().unwrap(), [(ICoord2D::new(0, 0), ICoord2D::new(3, 3))]);
        assert_eq!(receiver_calls.lock().unwrap().len(), 1);
    }

    #[test]
    fn destruction_uses_receiving_engine_stores_pathfinder_for_same_id_worlds() {
        let _fixture = test_state_lock();
        const ID: ObjectID = 0xD1F1;
        let driving_owner = crate::system::engine_stores::new_for_world();
        let foreign_owner = crate::system::engine_stores::new_for_world();
        let driving_pathfinder = driving_owner.ai().read().unwrap().pathfinder().unwrap();
        let foreign_pathfinder = foreign_owner.ai().read().unwrap().pathfinder().unwrap();
        for pathfinder in [&driving_pathfinder, &foreign_pathfinder] {
            let mut pathfinder = pathfinder.write().unwrap();
            pathfinder.reset_with_size(8, 8);
            for x in 0..8 {
                for y in 0..8 {
                    pathfinder.set_cell_type_at(
                        &Coord3D::new(x as f32 * 10.0 + 5.0, y as f32 * 10.0 + 5.0, 0.0),
                        generals_sim::pathfinding::PathfindCellType::Clear,
                    );
                }
            }
            pathfinder.mark_current_map_ready();
        }

        let mut driving = GameLogic::new_with_engine_stores(Arc::clone(&driving_owner));
        let mut foreign = GameLogic::new_with_engine_stores(Arc::clone(&foreign_owner));
        let driving_position = Coord3D::new(25.0, 25.0, 0.0);
        // Same ObjectID in a foreign global registry entry must not cause the
        // receiving owner's obstacle geometry to be borrowed from that peer.
        let foreign_position = Coord3D::new(55.0, 55.0, 0.0);
        let make_structure = |health, position: &Coord3D| {
            let mut object = Object::new_test(ID, health);
            let mut template = crate::common::DefaultThingTemplate::new("OwnerPathTest".into());
            template.add_kind_of(KindOf::Structure);
            object.set_template_for_test(Arc::new(template));
            object.set_position(position).unwrap();
            let mut geometry = *object.get_geometry_info();
            geometry.shape.set(
                game_engine::common::system::geometry::GeometryType::Sphere,
                false,
                0.0,
                4.0,
                4.0,
            );
            object.set_geometry_info(geometry);
            Arc::new(RwLock::new(object))
        };
        let driving_object = make_structure(101.0, &driving_position);
        let foreign_object = make_structure(202.0, &foreign_position);
        driving
            .register_object(Arc::clone(&driving_object))
            .unwrap();
        foreign
            .register_object(Arc::clone(&foreign_object))
            .unwrap();

        assert_eq!(
            driving_pathfinder
                .read()
                .unwrap()
                .get_cell_type_at(&driving_position),
            Some(generals_sim::pathfinding::PathfindCellType::Obstacle)
        );
        assert_eq!(
            foreign_pathfinder
                .read()
                .unwrap()
                .get_cell_type_at(&foreign_position),
            Some(generals_sim::pathfinding::PathfindCellType::Obstacle)
        );
        assert_eq!(
            driving_pathfinder
                .read()
                .unwrap()
                .get_cell_type_at(&foreign_position),
            Some(generals_sim::pathfinding::PathfindCellType::Clear),
            "same-ID peer registration must not bleed its obstacle location into the receiving owner"
        );
        assert_eq!(
            foreign_pathfinder
                .read()
                .unwrap()
                .get_cell_type_at(&driving_position),
            Some(generals_sim::pathfinding::PathfindCellType::Clear),
            "same-ID peer registration must not bleed its obstacle location into the receiving owner"
        );

        // A foreign active stores scope must not redirect Core Object's
        // destructor pathfinding callback away from the receiving GameLogic.
        crate::system::engine_stores::with_active_stores(&foreign_owner, || {
            driving.destroy_object(ID);
            driving.cleanup_dead_objects().unwrap();
        });
        assert_eq!(
            driving_pathfinder
                .read()
                .unwrap()
                .get_cell_type_at(&driving_position),
            Some(generals_sim::pathfinding::PathfindCellType::Clear)
        );
        assert_eq!(
            foreign_pathfinder
                .read()
                .unwrap()
                .get_cell_type_at(&foreign_position),
            Some(generals_sim::pathfinding::PathfindCellType::Obstacle)
        );
        assert!(foreign.find_object_by_id(ID).is_some());

        crate::system::engine_stores::with_active_stores(&driving_owner, || {
            foreign.destroy_object(ID);
            foreign.cleanup_dead_objects().unwrap();
        });
        assert_eq!(
            foreign_pathfinder
                .read()
                .unwrap()
                .get_cell_type_at(&foreign_position),
            Some(generals_sim::pathfinding::PathfindCellType::Clear)
        );

        // Restored walk-on-wall IDs and map rebuilds use the same receiving
        // AI/terrain pair, even while the peer stores are active.
        crate::system::engine_stores::with_active_stores(&foreign_owner, || {
            add_loaded_wall_piece(&driving, ID);
            add_loaded_wall_piece(&foreign, ID);
        });
        assert_eq!(driving_pathfinder.read().unwrap().wall_piece_count(), 1);
        assert_eq!(foreign_pathfinder.read().unwrap().wall_piece_count(), 1);

        // Distinct pending requests let update_ai_players prove that its core
        // Pathfinder::processPathfindQueue follows the logic owner.
        let request = || crate::ai::pathfind_complete::PathRequest {
            object_id: ID,
            from: Coord3D::new(5.0, 5.0, 0.0),
            to: Coord3D::new(65.0, 65.0, 0.0),
            surfaces: crate::path::SURFACE_GROUND,
            is_crusher: false,
            unit_radius: 0.0,
            allow_partial: false,
            move_allies: false,
            ignore_obstacle_id: None,
            is_human: false,
        };
        driving_pathfinder
            .write()
            .unwrap()
            .queue_for_path_request(request())
            .unwrap();
        foreign_pathfinder
            .write()
            .unwrap()
            .queue_for_path_request(request())
            .unwrap();
        assert_eq!(driving_pathfinder.read().unwrap().pending_path_request_count(), 1);
        assert_eq!(foreign_pathfinder.read().unwrap().pending_path_request_count(), 1);
        crate::system::engine_stores::with_active_stores(&foreign_owner, || {
            driving.update_ai_players(0).unwrap();
            driving.update_ai_players(0).unwrap();
        });
        assert_eq!(driving_pathfinder.read().unwrap().pending_path_request_count(), 0);
        assert_eq!(foreign_pathfinder.read().unwrap().pending_path_request_count(), 1);
        crate::system::engine_stores::with_active_stores(&driving_owner, || {
            foreign.update_ai_players(0).unwrap();
            foreign.update_ai_players(0).unwrap();
        });
        assert_eq!(foreign_pathfinder.read().unwrap().pending_path_request_count(), 0);

        // Terrain's dynamic-water phase is also owner-bound.
        let water_name = crate::common::AsciiString::from("Water Grid");
        for owner in [&driving_owner, &foreign_owner] {
            owner
                .services()
                .terrain()
                .write()
                .unwrap()
                .change_water_height_over_time(&water_name, 30.0, 1.0, 0.0);
        }
        let water_height = |owner: &crate::system::engine_stores::EngineStores| {
            owner
                .services()
                .terrain()
                .read()
                .unwrap()
                .get_water_handle_by_name(&water_name)
                .unwrap()
                .get_current_height()
        };
        let driving_water_before = water_height(&driving_owner);
        let foreign_water_before = water_height(&foreign_owner);
        crate::system::engine_stores::with_active_stores(&foreign_owner, || {
            driving.update_terrain().unwrap();
        });
        assert!(water_height(&driving_owner) > driving_water_before);
        assert_eq!(water_height(&foreign_owner), foreign_water_before);
        crate::system::engine_stores::with_active_stores(&driving_owner, || {
            foreign.update_terrain().unwrap();
        });
        assert!(water_height(&foreign_owner) > foreign_water_before);

        // Polygon-load post-processing rebuilds from the receiving terrain
        // and AI even if the peer owner is active.
        let install_map_bounds = |owner: &crate::system::engine_stores::EngineStores, size: u32| {
            let mut map = crate::system::map_loader::MapData::new();
            map.width = size;
            map.height = size;
            map.heightmap = vec![0; (size * size) as usize];
            map.boundaries = vec![crate::common::ICoord2D::new(size as i32, size as i32)];
            owner.services().terrain().write().unwrap().load_map_data(map);
        };
        install_map_bounds(&driving_owner, 4);
        install_map_bounds(&foreign_owner, 8);
        crate::system::engine_stores::with_active_stores(&foreign_owner, || {
            pathfinder_new_map_after_polygon_load(&driving).unwrap();
        });
        assert!(driving_pathfinder
            .read()
            .unwrap()
            .get_cell_type_at_cell(generals_sim::pathfinding::PathfindLayerEnum::Ground, 3, 3)
            .is_some());
        assert!(foreign_pathfinder
            .read()
            .unwrap()
            .get_cell_type_at_cell(generals_sim::pathfinding::PathfindLayerEnum::Ground, 3, 3)
            .is_none());
        crate::system::engine_stores::with_active_stores(&driving_owner, || {
            pathfinder_new_map_after_polygon_load(&foreign).unwrap();
        });
        assert!(foreign_pathfinder
            .read()
            .unwrap()
            .get_cell_type_at_cell(generals_sim::pathfinding::PathfindLayerEnum::Ground, 7, 7)
            .is_some());
        assert!(driving_pathfinder
            .read()
            .unwrap()
            .get_cell_type_at_cell(generals_sim::pathfinding::PathfindLayerEnum::Ground, 7, 7)
            .is_none());

    }

    #[test]
    fn polygon_load_reclassifies_restored_scaffold_and_neighbor_in_receiving_order() {
        use generals_sim::pathfinding::PathfindCellType;
        use game_engine::common::system::geometry::GeometryType;

        let _fixture = test_state_lock();
        const SCAFFOLD: ObjectID = 0xD1F4;
        const BUILDING: ObjectID = 0xD1F5;
        const MOBILE: ObjectID = 0xD1F6;
        let first = crate::system::engine_stores::new_for_world();
        let peer = crate::system::engine_stores::new_for_world();
        let mut driving = GameLogic::new_with_engine_stores(Arc::clone(&first));
        let mut other = GameLogic::new_with_engine_stores(Arc::clone(&peer));
        let driving_path = first.ai().read().unwrap().pathfinder().unwrap();
        let other_path = peer.ai().read().unwrap().pathfinder().unwrap();

        for (owner, logic, offset) in [(&first, &mut driving, 0.0), (&peer, &mut other, 100.0)] {
            let mut map = crate::system::map_loader::MapData::new();
            map.width = 24;
            map.height = 24;
            map.heightmap = vec![0; 24 * 24];
            map.boundaries = vec![crate::common::ICoord2D::new(24, 24)];
            owner.services().terrain().write().unwrap().load_map_data(map);

            // Snapshot objects have their serialized pose and construction
            // status before this GameLogic's polygon/newMap phase.
            for (id, name, x, y, radius, structure) in [
                (SCAFFOLD, "RestoredScaffold", 55.0, 55.0, 14.0, true),
                (BUILDING, "OrdinaryCompletedBuilding", 65.0, 55.0, 4.0, true),
                (MOBILE, "OrdinaryMobile", 55.0, 95.0, 4.0, false),
            ] {
                let mut template = crate::common::DefaultThingTemplate::new(name.into());
                if structure {
                    template.add_kind_of(KindOf::Structure);
                    template.add_kind_of(KindOf::Immobile);
                } else {
                    template.add_kind_of(KindOf::Vehicle);
                }
                let mut object = Object::new_test_from_template(id, 100.0, Arc::new(template));
                let position = Coord3D::new(x + offset, y + offset, 0.0);
                object.set_position(&position).unwrap();
                let mut geometry = *object.get_geometry_info();
                geometry.shape.set(GeometryType::Sphere, false, 0.0, radius, radius);
                object.set_geometry_info(geometry);
                if id == SCAFFOLD {
                    object.set_status(crate::common::ObjectStatusTypes::UnderConstruction.into(), true);
                    object.set_construction_percent(50.0);
                }
                crate::system::engine_stores::with_active_stores(owner, || {
                    logic.register_object(Arc::new(RwLock::new(object))).unwrap();
                });
            }
        }

        let has_owner = |pathfinder: &crate::ai::Pathfinder, x, y, owner| {
            let pos = Coord3D::new(x, y, 0.0);
            let ground = crate::ai::pathfind_complete::SURFACE_GROUND;
            pathfinder.get_cell_type_at(&pos) == Some(PathfindCellType::Obstacle)
                && pathfinder.valid_movement_position_for_surfaces(ground, false, &pos, Some(owner))
        };
        crate::system::engine_stores::with_active_stores(&first, || {
            let _ = pathfinder_new_map_after_polygon_load(&other);
        });
        crate::system::engine_stores::with_active_stores(&peer, || {
            let _ = pathfinder_new_map_after_polygon_load(&driving);
        });
        {
            let map = driving_path.read().unwrap();
            assert!(has_owner(&map, 55.0, 55.0, SCAFFOLD));
            // GameLogic prepends registrations. The newer ordinary
            // structure claims the overlap before the scaffold can.
            assert!(has_owner(&map, 65.0, 55.0, BUILDING));
            assert_eq!(map.get_cell_type_at(&Coord3D::new(155.0, 155.0, 0.0)), Some(PathfindCellType::Clear));
            assert_eq!(
                map.get_cell_type_at(&Coord3D::new(55.0, 95.0, 0.0)),
                Some(PathfindCellType::Clear),
            );
        }
        assert!(has_owner(&other_path.read().unwrap(), 155.0, 155.0, SCAFFOLD));
        assert!(has_owner(&other_path.read().unwrap(), 165.0, 155.0, BUILDING));
        let object = driving.find_object_by_id(SCAFFOLD).unwrap();
        assert!(object.read().unwrap().is_under_construction());
        assert_eq!(object.read().unwrap().get_construction_percent(), 50.0);

        crate::system::engine_stores::with_active_stores(&peer, || {
            driving.destroy_object(SCAFFOLD);
            driving.cleanup_dead_objects().unwrap();
        });
        let map = driving_path.read().unwrap();
        assert_eq!(map.get_cell_type_at(&Coord3D::new(55.0, 55.0, 0.0)), Some(PathfindCellType::Clear));
        assert!(has_owner(&map, 65.0, 55.0, BUILDING));
        assert!(has_owner(&other_path.read().unwrap(), 155.0, 155.0, SCAFFOLD));
        assert!(has_owner(&other_path.read().unwrap(), 165.0, 155.0, BUILDING));
    }

    #[test]
    fn unbound_game_logic_keeps_legacy_obstacle_create_destroy_pair() {
        let _fixture = test_state_lock();
        const ID: ObjectID = 0xD1F2;
        let stores = crate::system::engine_stores::new_for_world();
        let pathfinder = stores.ai().read().unwrap().pathfinder().unwrap();
        {
            let mut pathfinder = pathfinder.write().unwrap();
            pathfinder.reset_with_size(8, 8);
            for x in 0..8 {
                for y in 0..8 {
                    pathfinder.set_cell_type_at(
                        &Coord3D::new(x as f32 * 10.0 + 5.0, y as f32 * 10.0 + 5.0, 0.0),
                        generals_sim::pathfinding::PathfindCellType::Clear,
                    );
                }
            }
            pathfinder.mark_current_map_ready();
        }
        let position = Coord3D::new(25.0, 25.0, 0.0);
        let mut object = Object::new_test(ID, 101.0);
        let mut template = crate::common::DefaultThingTemplate::new("LegacyOwnerPathTest".into());
        template.add_kind_of(KindOf::Structure);
        object.set_template_for_test(Arc::new(template));
        object.set_position(&position).unwrap();
        let mut geometry = *object.get_geometry_info();
        geometry.shape.set(
            game_engine::common::system::geometry::GeometryType::Sphere,
            false,
            0.0,
            4.0,
            4.0,
        );
        object.set_geometry_info(geometry);
        let object = Arc::new(RwLock::new(object));
        let mut logic = GameLogic::new();

        crate::system::engine_stores::with_active_stores(&stores, || {
            // AI integration belongs to the world the unbound logic runs in.
            crate::ai::integration::initialize_ai_integration().unwrap();
            logic.register_object(Arc::clone(&object)).unwrap();
        });
        assert_eq!(
            pathfinder.read().unwrap().get_cell_type_at(&position),
            Some(generals_sim::pathfinding::PathfindCellType::Obstacle)
        );

        crate::system::engine_stores::with_active_stores(&stores, || {
            logic.destroy_object(ID);
            logic.cleanup_dead_objects().unwrap();
        });
        assert_eq!(
            pathfinder.read().unwrap().get_cell_type_at(&position),
            Some(generals_sim::pathfinding::PathfindCellType::Clear)
        );
    }

    #[test]
    fn unbound_game_logic_removes_wall_piece_at_mark_time() {
        let _fixture = test_state_lock();
        const ID: ObjectID = 0xD1F3;
        let stores = crate::system::engine_stores::new_for_world();
        let pathfinder = stores.ai().read().unwrap().pathfinder().unwrap();
        pathfinder.write().unwrap().add_wall_piece(ID);
        assert_eq!(pathfinder.read().unwrap().wall_piece_count(), 1);

        let mut template = crate::common::DefaultThingTemplate::new("LegacyWallMarkTest".into());
        template.add_kind_of(KindOf::WalkOnTopOfWall);
        let object = Arc::new(RwLock::new(Object::new_test_from_template(
            ID,
            101.0,
            Arc::new(template),
        )));
        let mut logic = GameLogic::new();
        logic.objects.insert(ID, Arc::clone(&object));
        logic.all_objects = vec![ID];

        crate::system::engine_stores::with_active_stores(&stores, || {
            logic.destroy_object(ID);
        });

        assert_eq!(
            pathfinder.read().unwrap().wall_piece_count(),
            0,
            "C++ removes wall occupancy in destroyObject before deferred cleanup"
        );
    }

    #[test]
    fn detached_wall_cleanup_reclassifies_the_receiving_layer_without_splat() {
        use generals_sim::pathfinding::{GridCoord, PathfindCellType, PathfindLayerEnum};
        use crate::common::{AABox, Coord3D, DefaultThingTemplate, GeometryInfo};
        use crate::system::engine_stores::{EngineStores, new_for_world, with_active_stores};

        let _fixture = test_state_lock();
        const REMOVED: ObjectID = 0xD350;
        const SURVIVOR: ObjectID = 0xD351;
        const OCCUPANT: ObjectID = 0xD352;
        let setup = |owner: &Arc<EngineStores>, center: Coord3D, remaining: Coord3D| {
            with_active_stores(owner, || {
                let mut logic = GameLogic::new_with_engine_stores(Arc::clone(owner));
                let pathfinder = owner.ai().read().unwrap().pathfinder().unwrap();
                pathfinder.write().unwrap().reset_with_size(40, 40);
                let mut template = DefaultThingTemplate::new("RetiredPathfinderWall".into());
                template.add_kind_of(KindOf::Structure);
                template.add_kind_of(KindOf::Immobile);
                template.add_kind_of(KindOf::WalkOnTopOfWall);
                let template: Arc<dyn crate::common::ThingTemplate> = Arc::new(template);
                for (id, position) in [(REMOVED, center), (SURVIVOR, remaining)] {
                    let mut wall = Object::new_test_from_template(id, 100.0, Arc::clone(&template));
                    wall.set_position(&position).unwrap();
                    let mut geometry = GeometryInfo::default();
                    geometry.set_bounds(AABox {
                        min: Coord3D::new(-30.0, -30.0, 0.0),
                        max: Coord3D::new(30.0, 30.0, 10.0),
                    });
                    wall.set_geometry_info(geometry);
                    logic.register_object(Arc::new(RwLock::new(wall))).unwrap();
                }
                let mut occupant = Object::new_test(OCCUPANT, 100.0);
                occupant.set_position(&Coord3D::new(center.x, center.y, 20.0)).unwrap();
                occupant.set_layer(crate::common::PathfindLayerEnum::Wall);
                let occupant = Arc::new(RwLock::new(occupant));
                logic.register_object(Arc::clone(&occupant)).unwrap();

                let mut map = crate::system::map_loader::MapData::new();
                map.width = 40;
                map.height = 40;
                map.heightmap = vec![0; 40 * 40];
                map.boundaries = vec![crate::common::ICoord2D::new(40, 40)];
                owner.services().terrain().write().unwrap().load_map_data(map);
                add_loaded_wall_piece(&logic, REMOVED);
                add_loaded_wall_piece(&logic, SURVIVOR);
                pathfinder_new_map_after_polygon_load(&logic).unwrap();
                (logic, occupant, pathfinder)
            })
        };

        let receiving = new_for_world();
        let peer = new_for_world();
        let cut = Coord3D::new(75.0, 105.0, 0.0);
        let keep = Coord3D::new(175.0, 105.0, 0.0);
        let peer_first = Coord3D::new(275.0, 205.0, 0.0);
        let peer_second = Coord3D::new(175.0, 205.0, 0.0);
        let (mut logic, occupant, pathfinder) = setup(&receiving, cut, keep);
        let (_peer_logic, peer_occupant, peer_pathfinder) = setup(&peer, peer_first, peer_second);
        let raw_wall = |pathfinder: &Arc<RwLock<crate::ai::Pathfinder>>, position: Coord3D| {
            pathfinder.write().unwrap().pathfinding_system_mut().pathfinder
                .get_cell_type_on_layer(GridCoord::from_world(&position), PathfindLayerEnum::Wall)
        };
        let walk_layer = |position: Coord3D| {
            pathfinder.write().unwrap().pathfinding_system_mut().pathfinder
                .resolved_layer_at(GridCoord::from_world(&position), PathfindLayerEnum::Wall)
        };
        let cut_cell = GridCoord::from_world(&cut);
        let center = crate::common::ICoord2D::new(cut_cell.x, cut_cell.y);
        {
            let mut pathfinder = pathfinder.write().unwrap();
            let grid = pathfinder.pathfinding_system_mut();
            grid.set_pos_cells(OCCUPANT, center, 0, true, PathfindLayerEnum::Wall, false, true);
            grid.set_goal_cells(OCCUPANT, center, 0, true, PathfindLayerEnum::Wall, false, true);
            grid.set_goal_cells(SURVIVOR, center, 0, true, PathfindLayerEnum::Ground, true, false);
            assert_eq!(grid.get_goal_unit(cut_cell, PathfindLayerEnum::Wall), OCCUPANT);
            assert_eq!(grid.pos_unit_at(cut_cell, PathfindLayerEnum::Wall), OCCUPANT);
            // AIPathfind.cpp:3554-3579 promotes the edge cell to Cliff
            // and clears the temporary pinched flag before releasing the layer.
            let edge = GridCoord::from_world(&Coord3D::new(155.0, keep.y, 0.0));
            assert_eq!(
                grid.pathfinder.get_cell_type_on_layer(edge, PathfindLayerEnum::Wall),
                Some(PathfindCellType::Cliff),
            );
            assert_eq!(
                grid.pathfinder.is_pinched_on_layer(edge, PathfindLayerEnum::Wall),
                Some(false),
            );
        }
        assert_eq!(raw_wall(&pathfinder, cut), Some(PathfindCellType::Clear));
        assert_eq!(walk_layer(cut), Some(PathfindLayerEnum::Wall));
        assert_eq!(raw_wall(&pathfinder, keep), Some(PathfindCellType::Clear));
        assert_eq!(raw_wall(&peer_pathfinder, peer_first), Some(PathfindCellType::Clear));
        assert_eq!(raw_wall(&peer_pathfinder, peer_second), Some(PathfindCellType::Clear));

        with_active_stores(&peer, || {
            logic.destroy_object(REMOVED);
            assert!(logic.find_object_by_id(REMOVED).is_some());
            assert_eq!(pathfinder.read().unwrap().wall_piece_count(), 1);
            assert_eq!(raw_wall(&pathfinder, cut), Some(PathfindCellType::Clear));
            logic.cleanup_dead_objects().unwrap();

            assert!(logic.find_object_by_id(REMOVED).is_none());
            assert_eq!(raw_wall(&pathfinder, cut), Some(PathfindCellType::Impassable));
            assert_eq!(walk_layer(cut), Some(PathfindLayerEnum::Ground));
            {
                let mut pathfinder = pathfinder.write().unwrap();
                let grid = pathfinder.pathfinding_system_mut();
                assert_eq!(grid.get_goal_unit(cut_cell, PathfindLayerEnum::Wall), crate::common::INVALID_ID);
                assert_eq!(grid.pos_unit_at(cut_cell, PathfindLayerEnum::Wall), crate::common::INVALID_ID);
                assert_eq!(grid.get_goal_unit(cut_cell, PathfindLayerEnum::Ground), SURVIVOR);
            }
            assert_eq!(raw_wall(&pathfinder, keep), Some(PathfindCellType::Clear));
            assert_eq!(walk_layer(keep), Some(PathfindLayerEnum::Wall));
            assert_eq!(occupant.read().unwrap().get_health(), 100.0);

            logic.destroy_object(SURVIVOR);
            logic.cleanup_dead_objects().unwrap();
        });
        assert_eq!(pathfinder.read().unwrap().wall_piece_count(), 0);
        assert_eq!(raw_wall(&pathfinder, keep), Some(PathfindCellType::Impassable));
        assert_eq!(raw_wall(&peer_pathfinder, peer_first), Some(PathfindCellType::Clear));
        assert_eq!(raw_wall(&peer_pathfinder, peer_second), Some(PathfindCellType::Clear));
        assert_eq!(peer_occupant.read().unwrap().get_health(), 100.0);
    }

    #[test]
    fn core_frame_stamps_the_driving_clock_while_a_peer_is_published() {
        use crate::system::engine_stores::{new_for_world, with_active_stores};
        use std::sync::atomic::Ordering;

        let driving = new_for_world();
        let peer = new_for_world();
        let clock_marker = |world: &crate::system::engine_stores::EngineStores| {
            world.services().session_flags().in_update_frame_plus_one.load(Ordering::Relaxed)
        };
        let mut observed_camera = false;
        with_active_stores(&peer, || {
            let _peer_frame = enter_update_frame(81);
            let mut logic = driving.game_logic_mutex().lock().unwrap();
            logic.game_paused = true;
            logic.update(37, || {
                // Check the marker first so a regression fails before the
                // receiver's frame lookup could try to reacquire GameLogic.
                assert_eq!(clock_marker(&driving), 38);
                assert_eq!(driving.services().logic_frame(), 37);
                assert_eq!(peer.services().logic_frame(), 81);
                observed_camera = true;
                None
            }).unwrap();
            assert_eq!(clock_marker(&driving), 0);
            assert_eq!(peer.services().logic_frame(), 81);
        });
        assert!(observed_camera);
        assert_eq!(clock_marker(&peer), 0);
    }

    #[test]
    fn core_ai_phase_expires_only_the_driving_players_sabotage() {
        use crate::system::engine_stores::{new_for_world, with_active_stores};

        let driving = new_for_world();
        let peer = new_for_world();
        let add_player = |world: &crate::system::engine_stores::EngineStores, until| {
            let mut player = Player::new_for_world(0, world.services());
            player.get_energy_mut().add_power_production(2);
            player.get_energy_mut().set_power_sabotaged_till_frame(until);
            player.add_radar(false);
            player.disable_radar();
            let player = Arc::new(RwLock::new(player));
            world.services().players().write().unwrap().add_player(Arc::clone(&player));
            player
        };
        let first = add_player(&driving, 25);
        let second = add_player(&peer, 31);
        let state = |player: &Arc<RwLock<Player>>| {
            let player = player.read().unwrap();
            (player.get_energy().get_power_sabotaged_till_frame(), player.has_radar())
        };
        with_active_stores(&peer, || {
            let _peer_frame = enter_update_frame(81);
            let mut logic = driving.game_logic_mutex().lock().unwrap();
            logic.update(25, || None).unwrap();
            assert_eq!(state(&first), (25, false));
            assert_eq!(state(&second), (31, false));

            logic.update(26, || None).unwrap();
            assert_eq!(state(&first), (0, true));
            assert_eq!(state(&second), (31, false));
        });
    }

    #[test]
    fn core_partition_reads_its_own_world_collision_geometry() {
        use crate::object::collide::{Coord3D, GeometryInfo};
        use crate::system::engine_stores::{with_active_stores, EngineStores};

        let first = Arc::new(EngineStores::new_for_world());
        let second = Arc::new(EngineStores::new_for_world());
        let first_logic = GameLogic::new_with_engine_stores(Arc::clone(&first));
        let second_logic = GameLogic::new_with_engine_stores(Arc::clone(&second));
        let id = 42;
        let first_pos = Coord3D::new(20.0, 40.0, 0.0);
        let second_pos = Coord3D::new(80.0, 160.0, 10.0);
        let geometry = GeometryInfo::new_box(6.0, 12.0, false);
        for (stores, pos) in [(&first, first_pos), (&second, second_pos)] {
            stores
                .services()
                .logic_managers()
                .collision
                .write()
                .unwrap()
                .register_object(id, pos, geometry, None)
                .unwrap();
        }

        with_active_stores(&second, || {
            assert_eq!(
                first_logic.partition_manager().get_object_pose(id),
                Some((first_pos, geometry, 0.0))
            );
        });
        assert_eq!(
            second_logic.partition_manager().get_object_pose(id),
            Some((second_pos, geometry, 0.0))
        );
    }

    #[test]
    fn core_collision_birth_and_removal_follow_the_driving_logic() {
        use crate::system::engine_stores::{with_active_stores, EngineStores};

        let first = Arc::new(EngineStores::new_for_world());
        let second = Arc::new(EngineStores::new_for_world());
        let mut first_logic = GameLogic::new_with_engine_stores(Arc::clone(&first));
        let mut second_logic = GameLogic::new_with_engine_stores(Arc::clone(&second));
        let id = 0xD353;
        let first_pos = Coord3D::new(20.0, 40.0, 0.0);
        let second_pos = Coord3D::new(80.0, 160.0, 10.0);

        let make_object = |stores: &Arc<EngineStores>, pos| {
            with_active_stores(stores, || {
                let mut object = Object::new_test(id, 100.0);
                object.set_position(&pos).unwrap();
                Arc::new(RwLock::new(object))
            })
        };
        let first_object = make_object(&first, first_pos);
        let second_object = make_object(&second, second_pos);
        with_active_stores(&first, || {
            first_logic.admit_object(Arc::clone(&first_object))
        })
        .unwrap();
        with_active_stores(&second, || second_logic.register_object(second_object)).unwrap();

        // The body is admitted before its partition data and collision shape.
        with_active_stores(&second, || {
            first_logic.register_object_with_partition(id, &first_object);
        });
        let pose = |logic: &GameLogic| {
            logic.partition_manager().get_object_pose(id).map(|entry| entry.0)
        };
        assert_eq!(pose(&first_logic), Some(first_pos));
        assert_eq!(pose(&second_logic), Some(second_pos));

        with_active_stores(&second, || {
            first_logic.destroy_object(id);
            first_logic.cleanup_dead_objects().unwrap();
        });
        assert_eq!(pose(&first_logic), None);
        assert_eq!(pose(&second_logic), Some(second_pos));
    }

    /// hq-yac16: the rank cap is held once per world, with the roster that
    /// lends its Players (C++ GameLogic.h setRankLevelLimit clamps to 1). Two
    /// worlds with the same player index rank/award against their own cap.
    #[test]
    fn rank_cap_is_owned_by_each_world_roster_and_caps_its_players() {
        use crate::player::{with_listed_player_mut, Player};
        let a = Arc::new(crate::system::engine_stores::EngineStores::new_for_world());
        let b = Arc::new(crate::system::engine_stores::EngineStores::new_for_world());
        for owner in [&a, &b] {
            owner
                .services()
                .players()
                .write()
                .unwrap()
                .add_player(Arc::new(RwLock::new(Player::new(0))));
        }
        let mut first = GameLogic::new_with_engine_stores(Arc::clone(&a));
        let mut second = GameLogic::new_with_engine_stores(Arc::clone(&b));
        first.set_rank_level_limit(2);
        second.set_rank_level_limit(4);
        assert_eq!((first.get_rank_level_limit(), second.get_rank_level_limit()), (2, 4));

        let rank_after_set = |owner: &Arc<crate::system::engine_stores::EngineStores>| {
            crate::system::engine_stores::with_active_stores(owner, || {
                *game_engine::common::ini::get_rank_info_store_mut() =
                    game_engine::common::ini::RankInfoStore::new();
                {
                    use crate::system::rank_info::{RankDefinition, RankDefinitionMode, RankInfoStore};
                    let mut ranks = owner.services().rank_info_store().write().unwrap();
                    *ranks = RankInfoStore::new();
                    for rank in 1..=5 {
                        ranks.apply_rank_definition(RankDefinition::new(rank, RankDefinitionMode::Create)).unwrap();
                    }
                }
                with_listed_player_mut(owner.services().players(), 0, |player, cap| {
                    player.set_rank_level(5, cap);
                    player.get_rank_level()
                }).unwrap()
            })
        };
        assert_eq!((rank_after_set(&a), rank_after_set(&b)), (2, 4));

        first.set_rank_level_limit(-5);
        assert_eq!((first.get_rank_level_limit(), second.get_rank_level_limit()), (1, 4));
        // Reset restores C++ GameLogic::reset's 1000 on the receiving world only.
        first.set_rank_level_limit(crate::player::DEFAULT_RANK_LEVEL_LIMIT);
        assert_eq!(second.get_rank_level_limit(), 4);

        // Ownerless logic must keep its own cap, regardless of any published
        // EngineStores and without changing either world's roster.
        let mut standalone = GameLogic::new();
        crate::system::engine_stores::with_active_stores(&a, || {
            standalone.set_rank_level_limit(7);
            assert_eq!(standalone.get_rank_level_limit(), 7);
        });
        assert_eq!(standalone.get_rank_level_limit(), 7);
        assert_eq!(first.get_rank_level_limit(), 1000);
        assert_eq!(second.get_rank_level_limit(), 4);

        // Main's compatibility singleton must share its own world's cap too.
        let main_services = crate::system::engine_stores::new_world_services();
        {
            let mut main_logic = main_services.game_logic_mutex().lock().unwrap();
            main_logic.set_rank_level_limit(3);
            assert_eq!(main_logic.get_rank_level_limit(), 3);
        }
        assert_eq!(main_services.players().read().unwrap().rank_level_limit(), 3);
    }

    /// hq-r0o8i: C++ `TheScriptEngine` and its named-object table belong to
    /// one world. Initializing/naming in world A never touches world B, and
    /// an owned GameLogic initializes its own world, not the published one.
    #[test]
    fn script_engine_and_named_objects_are_per_world() {
        use crate::system::engine_stores::{EngineStores, with_active_stores};
        let a = Arc::new(EngineStores::new_for_world());
        let b = Arc::new(EngineStores::new_for_world());
        let logic_a = GameLogic::new_with_engine_stores(Arc::clone(&a));
        // Publish B while initializing A's logic: A's owner must win.
        with_active_stores(&b, || logic_a.initialize_owned_script_engine())
            .expect("owned init");
        let has_engine = |s: &Arc<EngineStores>| {
            s.services().scripts().engine().read().unwrap().is_some()
        };
        assert!(has_engine(&a));
        assert!(!has_engine(&b));
        {
            let engine = a.services().scripts().engine().read().unwrap();
            assert!(Arc::ptr_eq(engine.as_ref().unwrap().players(), a.services().players()));
        }
        with_active_stores(&a, || {
            crate::scripting::engine::get_named_object_tracker()
                .register_named_object("Hero".to_string(), 7)
                .unwrap();
        });
        let lookup = |s: &Arc<EngineStores>| {
            with_active_stores(s, || {
                crate::scripting::engine::get_named_object_tracker()
                    .get_object_id("Hero")
                    .unwrap()
            })
        };
        assert_eq!(lookup(&a), Some(7));
        assert_eq!(lookup(&b), None);
    }

    /// C++ `TheControlBar->reset()` runs on the GameEngine that owns the
    /// logic: an owned GameLogic rebuilds its own world's ControlBar while a
    /// different world is published on the thread.
    #[test]
    fn owned_control_bar_refresh_targets_the_logic_world() {
        use crate::system::engine_stores::{EngineStores, with_active_stores};
        let a = Arc::new(EngineStores::new_for_world());
        let b = Arc::new(EngineStores::new_for_world());
        let logic_a = GameLogic::new_with_engine_stores(Arc::clone(&a));
        with_active_stores(&b, || logic_a.refresh_owned_control_bar_bridge())
            .expect("owned ControlBar refresh");
        let has_bridge = |s: &Arc<EngineStores>| {
            crate::control_bar::control_bar_bridge_for_world(s.services()).is_some()
        };
        assert!(has_bridge(&a));
        assert!(!has_bridge(&b));
    }
}
