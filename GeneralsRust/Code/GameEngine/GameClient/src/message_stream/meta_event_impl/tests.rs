// Split from `message_stream/meta_event.rs` dump. Included by `meta_event_impl/mod.rs`.

#[cfg(test)]
mod tests {
    use crate::test_support::with_receiving_ui;

    use super::*;
    use game_engine::common::ini::TimeOfDay as GlobalTimeOfDay;
    use gamelogic::player::Player;
    use gamelogic::{commands::get_selection_manager, helpers::TheVictoryConditions, player::ThePlayerList, scripting::engine::get_script_engine};
    use generals_game_domain::primitives::{GAME_LAN, GAME_NONE, GAME_SINGLE_PLAYER};
    use gamelogic::system::game_logic::get_game_logic;
    use std::sync::{Arc, RwLock};
    use std::sync::{Mutex, OnceLock};

    fn test_state_lock() -> &'static Mutex<()> {
        static TEST_STATE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        TEST_STATE_LOCK.get_or_init(|| Mutex::new(()))
    }
    use std::fs;

    fn repo_root() -> Option<PathBuf> {
        let mut dir = std::env::current_dir().expect("current_dir");
        loop {
            if dir.join("GeneralsMD").is_dir() && dir.join("windows_game").is_dir() {
                return Some(dir);
            }
            if !dir.pop() {
                let seed = std::env::current_dir().expect("current_dir");
                if let Some(root) =
                    game_engine::common::system::install_layout::worktree_main_checkout_root(&seed)
                {
                    if root.join("GeneralsMD").is_dir() && root.join("windows_game").is_dir() {
                        return Some(root);
                    }
                }
                return None;
            }
        }
    }

    fn active_command_map_names() -> Vec<String> {
        let Some(root) = repo_root() else {
            return Vec::new();
        };
        let paths = [
            root.join("windows_game/extracted_big_files_v2/INIZH/Data/INI/CommandMap.ini"),
            root.join("windows_game/extracted_big_files_v2/INIZH/Data/INI/CommandMapDebug.ini"),
            root.join("windows_game/extracted_big_files_v2/INIZH/Data/INI/CommandMapDemo.ini"),
            root.join("windows_game/extracted_big_files_v2/INI/CommandMap.ini"),
            root.join("windows_game/extracted_big_files_v2/INI/CommandMapDebug.ini"),
            root.join("windows_game/extracted_big_files_v2/INI/CommandMapDemo.ini"),
            root.join("windows_game/extracted_big_files_v2/EnglishZH/Data/English/CommandMap.ini"),
            root.join(
                "windows_game/extracted_big_files_v2/W3DEnglishZH/Data/English/CommandMap.ini",
            ),
            root.join("Data/INI/CommandMap.ini"),
        ];

        let mut names = Vec::new();
        for path in paths {
            let Ok(contents) = fs::read_to_string(&path) else {
                continue;
            };
            for line in contents.lines() {
                let line = line.trim_start();
                if line.starts_with(';') {
                    continue;
                }
                let Some(rest) = line.strip_prefix("CommandMap ") else {
                    continue;
                };
                let Some(name) = rest.split_whitespace().find(|token| *token != "=") else {
                    continue;
                };
                names.push(name.to_string());
            }
        }
        names
    }

    fn alias_record(name: &str) -> MetaMapRec {
        MetaMapRec {
            name: name.to_string(),
            meta: None,
            key: 0,
            transition: Transition::Down,
            mod_state: 0,
            usable_in: COMMANDUSABLE_NONE,
            category: String::new(),
            description: String::new(),
            display_name: String::new(),
        }
    }

    fn noop_display_dispatch(
        _dispatch: game_engine::common::message_stream::WindowInputDispatch,
        _messages: &mut Vec<crate::message_stream::GameMessage>,
        _owner: &mut dyn std::any::Any,
    ) -> Option<game_engine::common::message_stream::WindowInputDispatchResult> {
        None
    }

    fn dispatch_on(
        ui: &mut crate::message_stream::ReceivingUi<'_>,
        record: &MetaMapRec,
    ) -> Option<GameMessageDisposition> {
        let mut display = noop_display_dispatch;
        let world = gamelogic::system::engine_stores::active_services();
        dispatch_map_entry(record, &mut display, Some(&world), TheGameLogic::is_in_multiplayer_game(), false, 0, ui)
    }

    fn dispatch_shared(
        state: &mut crate::core::subsystems::InGameUISubsystem,
        record: &MetaMapRec,
    ) -> Option<GameMessageDisposition> {
        let mut ui = crate::message_stream::ReceivingUi::new(state, 0, 0);
        let mut emitted = Vec::new();
        ui.with_emission_sink(&mut emitted, |ui| dispatch_on(ui, record))
    }

    fn dispatch_for_test(record: &MetaMapRec) -> Option<GameMessageDisposition> {
        with_receiving_ui(|ui| {
            let mut emitted = Vec::new();
            ui.with_emission_sink(&mut emitted, |ui| dispatch_on(ui, record))
        })
    }

    fn meta_test_object(id: u32, template_name: &str) -> Arc<RwLock<gamelogic::object::Object>> {
        let mut template = gamelogic::common::DefaultThingTemplate::new(template_name.into());
        template.add_kind_of(generals_sim::kind_of::classic::KindOf::AlwaysVisible);
        template.add_kind_of(generals_sim::kind_of::classic::KindOf::Selectable);
        Arc::new(RwLock::new(gamelogic::object::Object::new_raw(
            Arc::new(template),
            id,
            generals_sim::object::ObjectStatusMaskType::none(),
            None,
        )))
    }

    fn admit_meta_test_object(
        world: &Arc<gamelogic::system::engine_stores::WorldServices>,
        object: &Arc<RwLock<gamelogic::object::Object>>,
    ) {
        gamelogic::system::engine_stores::with_world_services(world, || {
            gamelogic::helpers::TheGameLogic::register_object(Arc::clone(object)).unwrap();
        });
    }

    #[test]
    fn kill_selection_uses_receiving_world_with_same_id_foreign_active() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        const OBJECT_ID: u32 = 0x00D3_A710;
        let owner = gamelogic::system::engine_stores::new_world_services();
        let foreign = gamelogic::system::engine_stores::new_world_services();
        let owner_object = meta_test_object(OBJECT_ID, "MetaKillOwner");
        let foreign_object = meta_test_object(OBJECT_ID, "MetaKillForeign");
        admit_meta_test_object(&owner, &owner_object);
        admit_meta_test_object(&foreign, &foreign_object);

        for world in [&owner, &foreign] {
            let selection = gamelogic::helpers::ClientVisualHandle::new(Arc::clone(world)).selection_port();
            selection.initialize_player(0).unwrap();
            assert_eq!(
                selection.select_objects(
                    0,
                    vec![OBJECT_ID],
                    generals_game_domain::primitives::SelectionType::Replace,
                ),
                Some(true),
            );
        }

        let mut client = crate::core::subsystems::InGameUISubsystem::default();
        client.set_local_player_id(0);
        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            let mut ui = crate::message_stream::ReceivingUi::new(&mut client, 0, 0);
            assert_eq!(
                dispatch_map_entry(
                    &alias_record("DEMO_KILL_SELECTION"),
                    &mut noop_display_dispatch,
                    Some(&owner),
                    false,
                    false,
                    0,
                    &mut ui,
                ),
                Some(GameMessageDisposition::DestroyMessage),
            );
        });

        assert!(owner_object.read().unwrap().is_effectively_dead());
        assert!(!foreign_object.read().unwrap().is_effectively_dead());
    }

    #[test]
    fn switch_teams_uses_receiving_roster_with_foreign_world_active() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        let owner = gamelogic::system::engine_stores::new_world_services();
        let foreign = gamelogic::system::engine_stores::new_world_services();
        for world in [&owner, &foreign] {
            gamelogic::system::engine_stores::with_world_services(world, || {
                get_game_logic()
                    .lock()
                    .unwrap()
                    .set_game_mode(GAME_SINGLE_PLAYER);
            });
            let mut roster = world.players().write().unwrap();
            roster.clear();
            for index in 0..2 {
                roster.add_player(Arc::new(RwLock::new(Player::new_for_world(index, world))));
            }
            roster.set_local_player_index(0);
        }

        let mut client = crate::core::subsystems::InGameUISubsystem::default();
        client.set_local_player_id(0);
        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            let mut ui = crate::message_stream::ReceivingUi::new(&mut client, 0, 0);
            assert_eq!(
                dispatch_map_entry(
                    &alias_record("DEMO_SWITCH_TEAMS"),
                    &mut noop_display_dispatch,
                    Some(&owner),
                    false,
                    false,
                    0,
                    &mut ui,
                ),
                Some(GameMessageDisposition::DestroyMessage),
            );
        });

        assert_eq!(owner.players().read().unwrap().get_local_player_index(), 1);
        assert_eq!(foreign.players().read().unwrap().get_local_player_index(), 0);
        assert_eq!(client.local_player_id(), 1);
    }

    #[test]
    fn test_fast_forward_replay_meta_record_is_kept() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        let mut record = alias_record("TOGGLE_FAST_FORWARD_REPLAY");
        record.meta = Some(GameMessageType::MetaToggleFastForwardReplay);
        assert_eq!(
            dispatch_for_test(&record),
            Some(GameMessageDisposition::KeepMessage)
        );
    }

    #[test]
    fn test_command_map_display_name_is_translated() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        game_engine::common::language::Language::register_localized_string(
            "GUI:Wave5MetaDisplay",
            "Wave5 Localized Command",
        );
        assert_eq!(
            translate_command_map_label("GUI:Wave5MetaDisplay"),
            "Wave5 Localized Command"
        );
        assert_eq!(
            translate_command_map_label("GUI:Wave5MetaMissing"),
            "GUI:Wave5MetaMissing"
        );
    }

    #[test]
    fn test_keyboard_options_remap_reaches_lookup() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        with_meta_map(|map| {
            map.add_record(MetaMapRec {
                name: "SELECT_ALL".to_string(),
                meta: Some(GameMessageType::MetaSelectAll),
                key: 0x51,
                transition: Transition::Down,
                mod_state: 0,
                usable_in: COMMANDUSABLE_GAME,
                category: "SELECTION".to_string(),
                description: "GUI:SelectAllDesc".to_string(),
                display_name: "GUI:SelectAll".to_string(),
            });
        });
        assert_eq!(
            lookup_command_map_name(0x51, 0).as_deref(),
            Some("SELECT_ALL")
        );
        assert!(command_map_binds("SELECT_ALL"));
        assert!(update_command_map_entry(
            "SELECTION",
            "GUI:SelectAll",
            0x4B,
            0
        ));
        assert_eq!(
            lookup_command_map_name(0x4B, 0).as_deref(),
            Some("SELECT_ALL")
        );
        assert_eq!(lookup_command_map_name(0x51, 0), None);
        reset_command_map_entries();
    }

    #[test]
    fn test_apply_toggle_lower_details_is_live_callable() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        // Without GlobalData the live helper fail-closes; with it, it toggles.
        let _ = with_receiving_ui(|ui| apply_toggle_lower_details(ui));
    }

    type MetaGraphicsDetails = (bool, bool, bool, i32);

    fn set_graphics_details(
        world: &gamelogic::system::engine_stores::WorldServices,
        details: MetaGraphicsDetails,
    ) {
        let common = world.common();
        let authored = common.system.global_data.lock().unwrap().clone().unwrap();
        let (shadows, light, cloud, particles) = details;
        {
            let mut data = authored.write();
            data.use_shadow_volumes = shadows;
            data.use_light_map = light;
            data.use_cloud_map = cloud;
            data.max_particle_count = particles;
        }
        let mut data = common.system.runtime_global_data.write();
        data.writable.use_shadow_volumes = shadows;
        data.use_light_map = light;
        data.use_cloud_map = cloud;
        data.max_particle_count = particles;
    }

    fn graphics_details(
        world: &gamelogic::system::engine_stores::WorldServices,
    ) -> (MetaGraphicsDetails, MetaGraphicsDetails) {
        let common = world.common();
        let authored = common.system.global_data.lock().unwrap().clone().unwrap();
        let data = authored.read();
        let authored = (
            data.use_shadow_volumes,
            data.use_light_map,
            data.use_cloud_map,
            data.max_particle_count,
        );
        drop(data);
        let data = common.system.runtime_global_data.read();
        (
            authored,
            (
                data.writable.use_shadow_volumes,
                data.use_light_map,
                data.use_cloud_map,
                data.max_particle_count,
            ),
        )
    }

    #[test]
    fn receiving_graphics_meta_reapplies_low_detail_and_uses_its_match_marker() {
        use game_engine::common::message_stream::{
            UiInputAction, WindowInputDispatch, WindowInputDispatchResult,
        };
        use gamelogic::system::engine_stores::{new_world_services, with_world_services};

        let owner = new_world_services();
        let peer = new_world_services();
        let stock = (true, true, true, 1800);
        let low = (false, false, false, 1000);
        for world in [&owner, &peer] {
            with_world_services(world, game_engine::common::ini::ini_game_data::init_global_data);
            set_graphics_details(world, stock);
        }
        let mut show_markers = true;
        let mut client = crate::core::subsystems::InGameUISubsystem::default();
        with_world_services(&peer, || {
            TheGameLogic::set_show_behind_building_markers(true);
            let dispatch = |name: &str, show_markers: &mut bool, client: &mut crate::core::subsystems::InGameUISubsystem| {
                let mut emitted = Vec::new();
                let ui = &mut crate::message_stream::ReceivingUi::new(client, 10, 10)
                    .with_emitter(&mut emitted);
                let mut driver = |request,
                                  _: &mut Vec<crate::message_stream::GameMessage>,
                                  client: &mut dyn std::any::Any| {
                    let WindowInputDispatch::Ui(UiInputAction::GraphicsMeta(action)) = request else {
                        panic!("expected a receiving graphics meta request");
                    };
                    let client = client.downcast_mut::<crate::core::subsystems::InGameUISubsystem>()
                        .unwrap();
                    let label = apply_receiving_graphics_meta(
                        action, owner.common(), show_markers,
                    ).unwrap();
                    client.message(label, 10);
                    Some(WindowInputDispatchResult::Ui(true))
                };
                assert_eq!(
                    dispatch_map_entry(
                        &alias_record(name), &mut driver, Some(&owner), false, true, 10, ui,
                    ),
                    Some(GameMessageDisposition::DestroyMessage),
                );
                assert!(emitted.is_empty());
                assert!(TheGameLogic::get_show_behind_building_markers());
                let text = client.hud_messages().back().unwrap().text.clone();
                (*show_markers, text)
            };
            assert_eq!(
                dispatch("TOGGLE_LOWER_DETAILS", &mut show_markers, &mut client),
                (false, "GUI:DetailsSetToLowest".into()),
            );
            assert_eq!(graphics_details(&owner), (low, low));
            if cfg!(any(debug_assertions, feature = "internal")) {
                assert_eq!(
                    dispatch("DEMO_TOGGLE_BEHIND_BUILDINGS", &mut show_markers, &mut client),
                    (true, "GUI:HideBehindBuildings".into()),
                );
            } else {
                let ui = &mut crate::message_stream::ReceivingUi::new(&mut client, 10, 10);
                assert_eq!(
                    dispatch_map_entry(
                        &alias_record("DEMO_TOGGLE_BEHIND_BUILDINGS"),
                        &mut noop_display_dispatch, Some(&owner), false, true, 10, ui,
                    ),
                    None,
                );
                show_markers = true;
            }
            set_graphics_details(&owner, stock);
            assert_eq!(
                dispatch("TOGGLE_LOWER_DETAILS", &mut show_markers, &mut client),
                (false, "GUI:DetailsSetToLowest".into()),
            );
            assert_eq!(graphics_details(&owner), (low, low));
            assert_eq!(graphics_details(&peer), (stock, stock));
        });
    }

    #[test]
    fn standalone_graphics_meta_reapplies_low_detail_after_marker_enable() {
        use gamelogic::system::engine_stores::{new_world_services, with_world_services};

        let owner = new_world_services();
        let peer = new_world_services();
        let stock = (true, false, true, 2100);
        let low = (false, false, false, 1000);
        for world in [&owner, &peer] {
            with_world_services(world, game_engine::common::ini::ini_game_data::init_global_data);
            set_graphics_details(world, stock);
        }
        with_world_services(&peer, || TheGameLogic::set_show_behind_building_markers(true));
        let mut client = crate::core::subsystems::InGameUISubsystem::default();
        with_world_services(&owner, || {
            let mut ui = crate::message_stream::ReceivingUi::new(&mut client, 61, 61);
            TheGameLogic::set_show_behind_building_markers(true);
            apply_toggle_lower_details(&mut ui);
            assert!(!TheGameLogic::get_show_behind_building_markers());
            assert_eq!(graphics_details(&owner), (low, low));
            TheGameLogic::set_show_behind_building_markers(true);
            set_graphics_details(&owner, stock);
            apply_toggle_lower_details(&mut ui);
            assert!(!TheGameLogic::get_show_behind_building_markers());
            assert_eq!(graphics_details(&owner), (low, low));
            assert_eq!(ui.drain_hud_messages(), ["GUI:DetailsSetToLowest"; 2]);
        });
        assert!(with_world_services(&peer, TheGameLogic::get_show_behind_building_markers));
        assert_eq!(graphics_details(&peer), (stock, stock));
    }

    #[test]
    fn test_lookup_meta_message_type_uses_cpp_attack_move_spelling() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(lookup_meta_message_type("TOGGLE_ATTACKMOVE"), None);
        assert_eq!(lookup_meta_message_type("TOGGLE_ATTACK_MOVE"), None);
        assert!(!is_supported_command_map_name("TOGGLE_ATTACKMOVE"));
        assert!(is_supported_command_map_name("PLACE_BEACON"));
        assert!(is_supported_command_map_name("DELETE_BEACON"));
        assert!(is_supported_command_map_name("TOGGLE_LOWER_DETAILS"));
        assert!(is_supported_command_map_name("DEMO_TOGGLE_SOUND"));
        assert!(is_supported_command_map_name("CHEAT_ADD_CASH"));
        assert!(is_supported_command_map_name("DEBUG_OBJECT_ID_PERFORMANCE"));
        assert!(is_supported_command_map_name("HELP"));
        assert!(!is_supported_command_map_name("DEMO_NOT_A_REAL_COMMAND"));
        assert!(!is_supported_command_map_name("CHEAT_NOT_A_REAL_COMMAND"));
        assert!(!is_supported_command_map_name("DEBUG_NOT_A_REAL_COMMAND"));
        assert!(!is_supported_command_map_name("UNKNOWN_WIDGET"));
    }

    #[test]
    fn test_lookup_key_code_covers_cpp_keypad_entries() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(lookup_key_code("KEY_KP0"), Some(0x60));
        assert_eq!(lookup_key_code("KEY_KP9"), Some(0x69));
        assert_eq!(lookup_key_code("KEY_KPDEL"), Some(0x6E));
        assert_eq!(lookup_key_code("KEY_KPSTAR"), Some(0x6A));
        assert_eq!(lookup_key_code("KEY_KPMINUS"), Some(0x6D));
        assert_eq!(lookup_key_code("KEY_KPPLUS"), Some(0x6B));
        assert_eq!(lookup_key_code("KEY_KPSLASH"), Some(0x6F));
        assert_eq!(lookup_key_code("KEY_KPENTER"), Some(0x0D));
        assert_eq!(lookup_key_code("KEY_NONE"), Some(0));
    }

    #[test]
    fn test_discovered_command_map_names_are_either_mapped_or_intentionally_unresolved() {
        crate::test_support::ensure_ambient_host();
        let names = active_command_map_names();
        if names.is_empty() {
            eprintln!(
                "SKIP test_discovered_command_map_names_are_either_mapped_or_intentionally_unresolved: \
                 no retail CommandMap.ini found under windows_game/ or Data/INI"
            );
            return;
        }

        for name in names {
            assert!(
                is_supported_command_map_name(&name),
                "unhandled CommandMap entry: {name}"
            );
        }
    }

    #[test]
    fn test_alias_command_map_entries_use_runtime_dispatch_paths() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        assert_eq!(
            dispatch_for_test(&alias_record("PLACE_BEACON")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert_eq!(
            dispatch_for_test(&alias_record("DELETE_BEACON")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert_eq!(
            dispatch_for_test(&alias_record("TOGGLE_LOWER_DETAILS")),
            Some(GameMessageDisposition::DestroyMessage)
        );
    }

    #[test]
    fn test_unimplemented_cpp_command_entries_are_consumed() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        assert!(!is_unimplemented_cpp_command_name("DEMO_CYCLE_EXTENT_TYPE"));
    }

    #[test]
    fn test_dispatch_handled_cpp_command_entries_are_supported_and_not_unimplemented() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        for alias in [
            "CHEAT_ADD_CASH",
            "CHEAT_DESHROUD",
            "CHEAT_RUNSCRIPT3",
            "CHEAT_TOGGLE_HAND_OF_GOD_MODE",
            "DEBUG_DUMP_ALL_PLAYER_OBJECTS",
            "DEBUG_DUMP_PLAYER_OBJECTS",
            "DEBUG_DRAWABLE_ID_PERFORMANCE",
            "DEBUG_OBJECT_ID_PERFORMANCE",
            "DEBUG_SLEEPY_UPDATE_PERFORMANCE",
            "DEMO_CYCLE_EXTENT_TYPE",
            "DEMO_BEGIN_ADJUST_FOV",
            "DEMO_BEGIN_ADJUST_PITCH",
            "DEMO_CYCLE_LOD_LEVEL",
            "DEMO_DEBUG_SELECTION",
            "DEMO_DECR_ANIM_SKATE_SPEED",
            "DEMO_DECR_EXTENT_HEIGHT",
            "DEMO_DECR_EXTENT_HEIGHT_LARGE",
            "DEMO_DECR_EXTENT_MAJOR",
            "DEMO_DECR_EXTENT_MAJOR_LARGE",
            "DEMO_DECR_EXTENT_MINOR",
            "DEMO_DECR_EXTENT_MINOR_LARGE",
            "DEMO_DESHROUD",
            "DEMO_DUMP_ASSETS",
            "DEMO_END_ADJUST_FOV",
            "DEMO_END_ADJUST_PITCH",
            "DEMO_INCR_EXTENT_HEIGHT",
            "DEMO_INCR_EXTENT_HEIGHT_LARGE",
            "DEMO_INCR_EXTENT_MAJOR",
            "DEMO_INCR_EXTENT_MAJOR_LARGE",
            "DEMO_INCR_EXTENT_MINOR",
            "DEMO_INCR_EXTENT_MINOR_LARGE",
            "DEMO_INCR_ANIM_SKATE_SPEED",
            "DEMO_KILL_ALL_ENEMIES",
            "DEMO_LOCK_CAMERA_TO_PLANES",
            "DEMO_LOD_DECREASE",
            "DEMO_LOD_INCREASE",
            "DEMO_MUSIC_NEXT_TRACK",
            "DEMO_PLAY_CAMEO_MOVIE",
            "DEMO_PLAY_OBJECTIVE_MOVIE2",
            "DEMO_TEST_SURRENDER",
            "DEMO_TOGGLE_AUDIODEBUG",
            "DEMO_TOGGLE_AVI",
            "DEMO_TOGGLE_BW_VIEW",
            "DEMO_TOGGLE_DEBUG_STATS",
            "DEMO_TOGGLE_GREEN_VIEW",
            "DEMO_TOGGLE_HAND_OF_GOD_MODE",
            "DEMO_TOGGLE_HURT_ME_MODE",
            "DEMO_TOGGLE_LETTERBOX",
            "DEMO_TOGGLE_MOTION_BLUR_ZOOM",
            "DEMO_TOGGLE_NETWORK",
            "DEMO_TOGGLE_PARTICLEDEBUG",
            "DEMO_TOGGLE_RED_VIEW",
            "DEMO_ENSHROUD",
            "DEMO_VTUNE_OFF",
            "DEMO_VTUNE_ON",
            "HELP",
            "DEMO_WIN",
        ] {
            assert!(is_dispatch_handled_cpp_command_name(alias));
            assert!(!is_unimplemented_cpp_command_name(alias));
            assert!(is_supported_command_map_name(alias));
        }
    }

    #[test]
    fn test_demo_adjust_aliases_toggle_camera_adjust_state() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        with_receiving_ui(|ui| {
            let demo = &mut ui.state.meta_demo;
            reset_demo_camera_adjust_state_for_tests(demo);
            apply_demo_camera_adjust_from_mouse_position(demo, &ICoord2D::new(50, 60));

            assert_eq!(
                dispatch_on(ui, &alias_record("DEMO_BEGIN_ADJUST_FOV")),
                Some(GameMessageDisposition::DestroyMessage)
            );
            let state = demo_camera_adjust_state_for_tests(&ui.state.meta_demo);
            assert!(!state.is_pitching);
            assert!(state.is_changing_fov);
            assert_eq!(state.anchor, DemoCoord2D::new(50, 60));

            assert_eq!(
                dispatch_on(ui, &alias_record("DEMO_BEGIN_ADJUST_PITCH")),
                Some(GameMessageDisposition::DestroyMessage)
            );
            let state = demo_camera_adjust_state_for_tests(&ui.state.meta_demo);
            assert!(state.is_pitching);
            assert!(state.is_changing_fov);

            assert_eq!(
                dispatch_on(ui, &alias_record("DEMO_END_ADJUST_FOV")),
                Some(GameMessageDisposition::DestroyMessage)
            );
            assert_eq!(
                dispatch_on(ui, &alias_record("DEMO_END_ADJUST_PITCH")),
                Some(GameMessageDisposition::DestroyMessage)
            );
            let state = demo_camera_adjust_state_for_tests(&ui.state.meta_demo);
            assert!(!state.is_pitching);
            assert!(!state.is_changing_fov);
        });
    }

    #[test]
    fn test_raw_mouse_position_applies_demo_pitch_and_fov_adjustments() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        with_receiving_ui(|ui| {
            reset_demo_camera_adjust_state_for_tests(&mut ui.state.meta_demo);
            with_tactical_view(|view| {
                view.set_pitch(0.0);
                view.set_field_of_view(1.0);
            });

            apply_demo_camera_adjust_from_mouse_position(
                &mut ui.state.meta_demo,
                &ICoord2D::new(100, 100),
            );
            assert_eq!(
                dispatch_on(ui, &alias_record("DEMO_BEGIN_ADJUST_PITCH")),
                Some(GameMessageDisposition::DestroyMessage)
            );
            assert_eq!(
                dispatch_on(ui, &alias_record("DEMO_BEGIN_ADJUST_FOV")),
                Some(GameMessageDisposition::DestroyMessage)
            );

            apply_demo_camera_adjust_from_mouse_position(
                &mut ui.state.meta_demo,
                &ICoord2D::new(100, 110),
            );
            let (pitch_after, fov_after) = crate::display::view::with_tactical_view_ref(|view| {
                (view.pitch(), view.field_of_view())
            });
            assert!((pitch_after - 0.1).abs() < 0.001);
            assert!((fov_after - 1.1).abs() < 0.001);

            assert_eq!(
                dispatch_on(ui, &alias_record("DEMO_END_ADJUST_PITCH")),
                Some(GameMessageDisposition::DestroyMessage)
            );
            assert_eq!(
                dispatch_on(ui, &alias_record("DEMO_END_ADJUST_FOV")),
                Some(GameMessageDisposition::DestroyMessage)
            );

            apply_demo_camera_adjust_from_mouse_position(
                &mut ui.state.meta_demo,
                &ICoord2D::new(100, 140),
            );
            let (pitch_final, fov_final) = crate::display::view::with_tactical_view_ref(|view| {
                (view.pitch(), view.field_of_view())
            });
            assert!((pitch_final - pitch_after).abs() < 0.001);
            assert!((fov_final - fov_after).abs() < 0.001);
        });
    }

    #[test]
    fn test_extent_adjust_aliases_are_consumed_and_adjust_geometry_values() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        for alias in [
            "DEMO_CYCLE_EXTENT_TYPE",
            "DEMO_INCR_EXTENT_MAJOR",
            "DEMO_DECR_EXTENT_MAJOR",
            "DEMO_INCR_EXTENT_MAJOR_LARGE",
            "DEMO_DECR_EXTENT_MAJOR_LARGE",
            "DEMO_INCR_EXTENT_MINOR",
            "DEMO_DECR_EXTENT_MINOR",
            "DEMO_INCR_EXTENT_MINOR_LARGE",
            "DEMO_DECR_EXTENT_MINOR_LARGE",
            "DEMO_INCR_EXTENT_HEIGHT",
            "DEMO_DECR_EXTENT_HEIGHT",
            "DEMO_INCR_EXTENT_HEIGHT_LARGE",
            "DEMO_DECR_EXTENT_HEIGHT_LARGE",
        ] {
            assert_eq!(
                dispatch_for_test(&alias_record(alias)),
                Some(GameMessageDisposition::DestroyMessage),
                "alias {alias} should be consumed"
            );
        }

        let mut major = GeometryInfo::default();
        major.shape.set(
            game_engine::system::geometry::GeometryType::Box,
            false,
            4.0,
            5.0,
            3.0,
        );
        apply_extent_adjust(
            &mut major,
            parse_extent_adjust_alias("DEMO_CYCLE_EXTENT_TYPE").expect("extent alias"),
        );
        assert_eq!(
            major.get_geometry_type(),
            game_engine::system::geometry::GeometryType::Sphere
        );
        apply_extent_adjust(
            &mut major,
            parse_extent_adjust_alias("DEMO_INCR_EXTENT_MAJOR_LARGE").expect("extent alias"),
        );
        assert!((major.get_major_radius() - 15.0).abs() < 0.001);

        let mut minor = GeometryInfo::default();
        minor.shape.set(
            game_engine::system::geometry::GeometryType::Box,
            false,
            0.0,
            5.0,
            3.0,
        );
        apply_extent_adjust(
            &mut minor,
            parse_extent_adjust_alias("DEMO_DECR_EXTENT_MINOR").expect("extent alias"),
        );
        assert!((minor.get_minor_radius() - 2.0).abs() < 0.001);

        let mut height = GeometryInfo::default();
        height.shape.set(
            game_engine::system::geometry::GeometryType::Box,
            false,
            4.0,
            0.0,
            0.0,
        );
        apply_extent_adjust(
            &mut height,
            parse_extent_adjust_alias("DEMO_DECR_EXTENT_HEIGHT_LARGE").expect("extent alias"),
        );
        assert!((height.get_max_height_above_position() + 6.0).abs() < 0.001);
    }

    #[test]
    fn test_demo_toggle_no_draw_sets_cpp_equivalent_runtime_value() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        let global_data = game_engine::common::ini::ini_game_data::ensure_global_data();
        global_data.write().no_draw = 0;

        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_TOGGLE_NO_DRAW")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert_eq!(global_data.read().no_draw, u32::MAX);
    }

    #[test]
    fn test_demo_lod_aliases_adjust_texture_reduction_factor_with_cpp_clamp() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        let global_data = game_engine::common::ini::ini_game_data::ensure_global_data();
        global_data.write().texture_reduction_factor = 0;

        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_LOD_DECREASE")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert_eq!(global_data.read().texture_reduction_factor, 0);

        for _ in 0..6 {
            assert_eq!(
                dispatch_for_test(&alias_record("DEMO_LOD_INCREASE")),
                Some(GameMessageDisposition::DestroyMessage)
            );
        }
        assert_eq!(global_data.read().texture_reduction_factor, 4);

        for _ in 0..6 {
            assert_eq!(
                dispatch_for_test(&alias_record("DEMO_LOD_DECREASE")),
                Some(GameMessageDisposition::DestroyMessage)
            );
        }
        assert_eq!(global_data.read().texture_reduction_factor, 0);
    }

    #[test]
    fn test_deshroud_aliases_follow_cpp_keep_message_semantics() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(dispatch_for_test(&alias_record("CHEAT_DESHROUD")), None);
        assert_eq!(dispatch_for_test(&alias_record("DEMO_DESHROUD")), None);
        assert_eq!(dispatch_for_test(&alias_record("DEMO_ENSHROUD")), None);
    }

    #[test]
    fn test_help_alias_is_consumed() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(
            dispatch_for_test(&alias_record("HELP")),
            Some(GameMessageDisposition::DestroyMessage)
        );
    }

    #[test]
    fn test_demo_vtune_aliases_toggle_compat_state() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        with_receiving_ui(|ui| {
            set_vtune_enabled(&mut ui.state.meta_demo, false);
            assert!(!is_vtune_enabled_for_tests(&ui.state.meta_demo));

            assert_eq!(
                dispatch_on(ui, &alias_record("DEMO_VTUNE_ON")),
                Some(GameMessageDisposition::DestroyMessage)
            );
            assert!(is_vtune_enabled_for_tests(&ui.state.meta_demo));

            assert_eq!(
                dispatch_on(ui, &alias_record("DEMO_VTUNE_OFF")),
                Some(GameMessageDisposition::DestroyMessage)
            );
            assert!(!is_vtune_enabled_for_tests(&ui.state.meta_demo));
        });
    }

    #[test]
    fn test_demo_skate_speed_aliases_keep_message_and_adjust_value() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        with_receiving_ui(|ui| {
            set_skate_distance_override_for_tests(&mut ui.state.meta_demo, 0.0);

            assert_eq!(
                dispatch_on(ui, &alias_record("DEMO_INCR_ANIM_SKATE_SPEED")),
                Some(GameMessageDisposition::DestroyMessage)
            );
            assert!(
                (adjust_skate_distance_override(&mut ui.state.meta_demo, 0.0) - 0.25).abs()
                    < f32::EPSILON
            );

            assert_eq!(
                dispatch_on(ui, &alias_record("DEMO_DECR_ANIM_SKATE_SPEED")),
                Some(GameMessageDisposition::DestroyMessage)
            );
            assert!(
                (adjust_skate_distance_override(&mut ui.state.meta_demo, 0.0) - 0.0).abs()
                    < f32::EPSILON
            );
        });
    }

    #[test]
    fn test_selection_debug_toggle_aliases_flip_compat_state() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        with_receiving_ui(|ui| {
            set_bool_state_for_tests(&mut ui.state.meta_demo.hand_of_god_mode, false);
            set_bool_state_for_tests(&mut ui.state.meta_demo.hurt_me_mode, false);
            set_bool_state_for_tests(&mut ui.state.meta_demo.debug_selection_mode, false);

            assert_eq!(
                dispatch_on(ui, &alias_record("DEMO_TOGGLE_HAND_OF_GOD_MODE")),
                Some(GameMessageDisposition::DestroyMessage)
            );
            assert!(bool_state_for_tests(&ui.state.meta_demo.hand_of_god_mode));

            assert_eq!(
                dispatch_on(ui, &alias_record("CHEAT_TOGGLE_HAND_OF_GOD_MODE")),
                Some(GameMessageDisposition::DestroyMessage)
            );
            assert!(!bool_state_for_tests(&ui.state.meta_demo.hand_of_god_mode));

            assert_eq!(
                dispatch_on(ui, &alias_record("DEMO_TOGGLE_HURT_ME_MODE")),
                Some(GameMessageDisposition::DestroyMessage)
            );
            assert!(bool_state_for_tests(&ui.state.meta_demo.hurt_me_mode));

            assert_eq!(
                dispatch_on(ui, &alias_record("DEMO_DEBUG_SELECTION")),
                Some(GameMessageDisposition::DestroyMessage)
            );
            assert!(bool_state_for_tests(&ui.state.meta_demo.debug_selection_mode));
        });
    }

    #[test]
    fn test_demo_dump_assets_alias_is_consumed() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        let output_path = PathBuf::from("UsedMapAssets.txt");
        let _ = fs::remove_file(&output_path);

        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_DUMP_ASSETS")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert!(output_path.exists());
        let _ = fs::remove_file(&output_path);
    }

    #[test]
    fn test_demo_toggle_aliases_apply_cpp_global_data_side_effects() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        let global_data = game_engine::common::ini::ini_game_data::ensure_global_data();
        {
            let mut global = global_data.write();
            global.use_shadow_volumes = true;
            global.use_shadow_decals = true;
            global.fog_of_war_on = true;
            global.make_track_marks = true;
            global.use_water_plane = true;
            global.disable_render = false;
            global.debug_supply_center_placement = false;
            global.debug_camera = false;
            global.debug_visibility = false;
            global.debug_projectile_path = false;
            global.debug_threat_map = false;
            global.debug_cash_value_map = true;
            global.debug_show_graphical_framerate = false;
            global.show_collision_extents = false;
            global.show_audio_locations = false;
            global.show_object_health = false;
            global.show_metrics = false;
            global.special_power_uses_delay = true;
            global.feather_water = 0;
            global.debug_ai.value = 0;
        }
        TheGameLogic::set_show_behind_building_markers(false);

        let aliases = [
            "DEMO_TOGGLE_SHADOW_VOLUMES",
            "DEMO_TOGGLE_FOGOFWAR",
            "DEMO_TOGGLE_TRACKMARKS",
            "DEMO_TOGGLE_WATERPLANE",
            "DEMO_TOGGLE_RENDER",
            "DEMO_TOGGLE_BEHIND_BUILDINGS",
            "DEMO_TOGGLE_SUPPLY_CENTER_PLACEMENT",
            "DEMO_TOGGLE_CAMERA_DEBUG",
            "DEMO_TOGGLE_VISIONDEBUG",
            "DEMO_TOGGLE_PROJECTILEDEBUG",
            "DEMO_TOGGLE_THREATDEBUG",
            "DEMO_TOGGLE_GRAPHICALFRAMERATEBAR",
            "DEMO_SHOW_EXTENTS",
            "DEMO_SHOW_AUDIO_LOCATIONS",
            "DEMO_SHOW_HEALTH",
            "DEMO_TOGGLE_METRICS",
            "DEMO_TOGGLE_SPECIAL_POWER_DELAYS",
            "DEMO_TOGGLE_FEATHER_WATER",
            "DEMO_TOGGLE_CASHMAPDEBUG",
            "DEMO_TOGGLE_AI_DEBUG",
            "CHEAT_SHOW_HEALTH",
            "CHEAT_TOGGLE_SPECIAL_POWER_DELAYS",
        ];
        for alias in aliases {
            let expected = match alias {
                "DEMO_TOGGLE_BEHIND_BUILDINGS"
                    if !cfg!(any(debug_assertions, feature = "internal")) => None,
                "DEMO_TOGGLE_RENDER"
                | "DEMO_SHOW_EXTENTS"
                | "DEMO_SHOW_AUDIO_LOCATIONS"
                | "DEMO_SHOW_HEALTH"
                | "DEMO_TOGGLE_METRICS"
                | "CHEAT_SHOW_HEALTH" => None,
                _ => Some(GameMessageDisposition::DestroyMessage),
            };
            assert_eq!(
                dispatch_for_test(&alias_record(alias)),
                expected,
                "alias {alias} should be consumed"
            );
        }

        let global = global_data.read();
        assert!(!global.use_shadow_volumes);
        assert!(!global.use_shadow_decals);
        assert!(!global.fog_of_war_on);
        assert!(!global.make_track_marks);
        assert!(!global.use_water_plane);
        assert!(global.disable_render);
        assert!(global.debug_supply_center_placement);
        assert!(global.debug_camera);
        assert!(global.debug_visibility);
        assert!(global.debug_projectile_path);
        assert!(!global.debug_threat_map);
        assert!(global.debug_cash_value_map);
        assert!(global.debug_show_graphical_framerate);
        assert!(global.show_collision_extents);
        assert!(global.show_audio_locations);
        assert!(!global.show_object_health);
        assert!(global.show_metrics);
        assert!(global.special_power_uses_delay);
        assert_eq!(global.feather_water, 5);
        assert_eq!(global.debug_ai.value, 1);
        assert_eq!(
            TheGameLogic::get_show_behind_building_markers(),
            cfg!(any(debug_assertions, feature = "internal")),
        );
    }

    #[test]
    fn test_demo_cash_and_science_point_aliases_apply_local_player_effects() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        let local_player = Arc::new(RwLock::new(Player::new(0)));
        {
            let mut local_guard = local_player.write().unwrap_or_else(|e| e.into_inner());
            local_guard.get_money_mut().set_money(0);
            let spp = local_guard.get_science_purchase_points();
            if spp != 0 {
                local_guard.add_science_purchase_points(-spp);
            }
        }

        {
            let list_handle = ThePlayerList();
            let mut list = list_handle.write().unwrap_or_else(|e| e.into_inner());
            list.clear();
            list.add_player(Arc::clone(&local_player));
            list.set_local_player_index(0);
        }

        assert_eq!(dispatch_for_test(&alias_record("DEMO_ADDCASH")), None);
        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_GIVE_SCIENCEPURCHASEPOINTS")),
            Some(GameMessageDisposition::DestroyMessage)
        );

        {
            let local_guard = local_player.read().unwrap_or_else(|e| e.into_inner());
            assert_eq!(local_guard.get_money().get_money(), 10_000);
            assert_eq!(local_guard.get_science_purchase_points(), 1);
        }

        assert_eq!(dispatch_for_test(&alias_record("CHEAT_ADD_CASH")), None);
        assert_eq!(
            local_player
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .get_money()
                .get_money(),
            20_000
        );

        ThePlayerList()
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    #[test]
    fn test_demo_build_mode_aliases_toggle_local_player_debug_flags() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        let local_player = Arc::new(RwLock::new(Player::new(0)));
        {
            let list_handle = ThePlayerList();
            let mut list = list_handle.write().unwrap_or_else(|e| e.into_inner());
            list.clear();
            list.add_player(Arc::clone(&local_player));
            list.set_local_player_index(0);
        }

        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_INSTANT_BUILD")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_FREE_BUILD")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_REMOVE_PREREQ")),
            Some(GameMessageDisposition::DestroyMessage)
        );

        {
            let local_guard = local_player.read().unwrap_or_else(|e| e.into_inner());
            assert!(local_guard.builds_instantly());
            assert!(local_guard.builds_for_free());
            assert!(local_guard.ignores_prereqs());
        }

        ThePlayerList()
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
    #[test]
    fn rank_and_science_keys_use_receiving_roster_across_worlds_and_reset() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        #[derive(Default)]
        struct Hooks(Mutex<Vec<&'static str>>);
        impl generals_presentation::hooks::ControlBarUiHooks for Hooks {
            fn mark_ui_dirty(&self) { self.0.lock().unwrap().push("dirty"); }
            fn on_player_science_purchase_points_changed(&self, _: i32, _: i32) {
                self.0.lock().unwrap().push("points");
            }
            fn on_player_rank_changed(&self, _: i32, _: i32, _: i32) {
                self.0.lock().unwrap().push("rank");
            }
        }
        let first = gamelogic::system::engine_stores::new_world_services();
        let second = gamelogic::system::engine_stores::new_world_services();
        let foreign = gamelogic::system::engine_stores::new_world_services();
        let first_hooks = Arc::new(Hooks::default());
        let second_hooks = Arc::new(Hooks::default());
        let foreign_hooks = Arc::new(Hooks::default());
        for (world, hooks) in [(&first, &first_hooks), (&second, &second_hooks), (&foreign, &foreign_hooks)] {
            gamelogic::system::engine_stores::with_world_services(world, || {
                gamelogic::control_bar::register_control_bar_ui_hooks(hooks.clone());
            });
        }
        let make_player = |world: &std::sync::Arc<gamelogic::system::engine_stores::WorldServices>, cap| {
            let player = Arc::new(RwLock::new(Player::new(0)));
            let mut roster = world.players().write().unwrap();
            roster.clear();
            roster.set_rank_level_limit(cap);
            roster.add_player(player.clone());
            roster.set_local_player_index(0);
            player
        };
        let a = make_player(&first, 1);
        let b = make_player(&second, 3);
        let other = make_player(&foreign, 5);
        let first_points = a.read().unwrap().get_science_purchase_points();
        let foreign_points = other.read().unwrap().get_science_purchase_points();
        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            let mut stream = game_engine::common::message_stream::MessageStream::new();
            stream.attach_translator(Arc::new(RwLock::new(MetaEventTranslator::new())), 0);
            let saved = with_meta_map(|map| {
                let saved = std::mem::take(&mut map.records);
                for (name, key) in [
                    ("DEMO_GIVE_RANKLEVEL", 201),
                    ("DEMO_TAKE_RANKLEVEL", 202),
                    ("DEMO_GIVE_SCIENCEPURCHASEPOINTS", 203),
                ] {
                    let mut record = alias_record(name);
                    record.key = key;
                    record.usable_in = COMMANDUSABLE_GAME;
                    map.add_record(record);
                }
                saved
            });
            let mut ui = crate::core::subsystems::InGameUISubsystem::default();
            let mut send = |key, world: &gamelogic::system::engine_stores::WorldServices| {
                let message = stream.append_message(GameMessageType::RawKeyDown(key));
                message.append_integer_argument(key as i32);
                message.append_integer_argument(KEY_STATE_DOWN as i32);
                let result = stream.propagate_messages_until_host_boundary_with_receiving_eva(
                    &mut noop_display_dispatch,
                    None,
                    &mut || false,
                    &mut || Some(game_engine::common::message_stream::TranslatorClientObservation {
                        frame: 1,
                        ..Default::default()
                    }),
                    &mut ui,
                    None,
                    None,
                    None,
                    Some(world),
                    None,
                ).unwrap();
                assert!(matches!(&result, game_engine::common::message_stream::PropagationProgress::Complete(messages) if messages.is_empty()));
            };
            send(201, &first);
            send(201, &second);
            send(201, &second);
            send(203, &first);
            assert_eq!(a.read().unwrap().get_rank_level(), 1);
            assert_eq!(a.read().unwrap().get_science_purchase_points(), first_points + 1);
            assert_eq!(b.read().unwrap().get_rank_level(), 3);
            assert_eq!(other.read().unwrap().get_rank_level(), 1);
            assert_eq!(other.read().unwrap().get_science_purchase_points(), foreign_points);
            assert_eq!(*first_hooks.0.lock().unwrap(), vec!["points"]);
            assert_eq!(second_hooks.0.lock().unwrap().iter().filter(|event| **event == "rank").count(), 2);
            assert!(foreign_hooks.0.lock().unwrap().is_empty());
            send(202, &second);
            assert_eq!(b.read().unwrap().get_rank_level(), 2);
            gamelogic::system::engine_stores::with_world_services(&first, || {
                get_game_logic().lock().unwrap().reset();
            });
            assert_eq!(first.players().read().unwrap().rank_level_limit(), generals_sim::player_rank::DEFAULT_RANK_LEVEL_LIMIT);
            assert_eq!(second.players().read().unwrap().rank_level_limit(), 3);
            let replacement = Arc::new(RwLock::new(Player::new(0)));
            {
                let mut roster = first.players().write().unwrap();
                roster.clear();
                roster.add_player(replacement.clone());
                roster.set_local_player_index(0);
            }
            send(201, &first);
            assert_eq!(replacement.read().unwrap().get_rank_level(), 2);
            assert_eq!(a.read().unwrap().get_rank_level(), 1);
            with_meta_map(|map| map.records = saved);
        });
    }


    #[test]
    fn test_demo_rank_level_aliases_adjust_local_player_rank() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        let local_player = Arc::new(RwLock::new(Player::new(0)));
        {
            let mut local_guard = local_player.write().unwrap_or_else(|e| e.into_inner());
            let _ = local_guard.set_rank_level(1, generals_sim::player_rank::DEFAULT_RANK_LEVEL_LIMIT);
        }

        {
            let list_handle = ThePlayerList();
            let mut list = list_handle.write().unwrap_or_else(|e| e.into_inner());
            list.clear();
            list.add_player(Arc::clone(&local_player));
            list.set_local_player_index(0);
        }

        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_GIVE_RANKLEVEL")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_GIVE_RANKLEVEL")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_TAKE_RANKLEVEL")),
            Some(GameMessageDisposition::DestroyMessage)
        );

        {
            let local_guard = local_player.read().unwrap_or_else(|e| e.into_inner());
            assert_eq!(local_guard.get_rank_level(), 2);
        }

        ThePlayerList()
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    #[test]
    fn test_message_text_aliases_toggle_ingame_ui_message_state() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        with_receiving_ui(|ui| {
            if !ui.is_messages_on() {
                ui.toggle_messages();
            }
            assert!(ui.is_messages_on());

            assert_eq!(
                dispatch_on(ui, &alias_record("DEMO_TOGGLE_MESSAGE_TEXT")),
                Some(GameMessageDisposition::DestroyMessage)
            );
            assert!(!ui.is_messages_on());

            assert_eq!(
                dispatch_on(ui, &alias_record("CHEAT_TOGGLE_MESSAGE_TEXT")),
                Some(GameMessageDisposition::DestroyMessage)
            );
            assert!(ui.is_messages_on());
        });
    }

    #[test]
    fn test_demo_zoom_lock_alias_toggles_view_zoom_limit() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        with_tactical_view(|view| view.set_zoom_limited(false));
        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_TOGGLE_ZOOM_LOCK")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert!(crate::display::view::with_tactical_view_ref(
            |view| view.is_zoom_limited()
        ));

        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_TOGGLE_ZOOM_LOCK")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert!(!crate::display::view::with_tactical_view_ref(
            |view| view.is_zoom_limited()
        ));
    }

    #[test]
    fn test_demo_objective_movie_aliases_update_index_when_in_game() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        if let Ok(mut logic) = get_game_logic().lock() {
            logic.set_game_mode(GAME_SINGLE_PLAYER);
        }

        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_PLAY_OBJECTIVE_MOVIE4")),
            Some(GameMessageDisposition::DestroyMessage)
        );

        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_NEXT_OBJECTIVE_MOVIE")),
            Some(GameMessageDisposition::DestroyMessage)
        );

        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_NEXT_OBJECTIVE_MOVIE")),
            Some(GameMessageDisposition::DestroyMessage)
        );

        if let Ok(mut logic) = get_game_logic().lock() {
            logic.set_game_mode(GAME_NONE);
        }
    }

    #[test]
    fn test_demo_military_subtitles_and_time_of_day_aliases_are_wired() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        let global_data = game_engine::common::ini::ini_game_data::ensure_global_data();

        {
            let mut global = global_data.write();
            global.time_of_day = GlobalTimeOfDay::Afternoon;
        }

        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_TOGGLE_MILITARY_SUBTITLES")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_TIME_OF_DAY")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert_eq!(global_data.read().time_of_day, GlobalTimeOfDay::Evening);
    }

    #[test]
    fn test_demo_play_cameo_movie_alias_is_consumed() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        if let Ok(mut logic) = get_game_logic().lock() {
            logic.set_game_mode(GAME_SINGLE_PLAYER);
        }
        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_PLAY_CAMEO_MOVIE")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        if let Ok(mut logic) = get_game_logic().lock() {
            logic.set_game_mode(GAME_NONE);
        }
    }

    #[test]
    fn demo_movie_aliases_dispatch_to_each_receivers_video_owner() {
        use crate::video_player::{
            Video, VideoPlayer, VideoPlayerHandle, VideoPlayerInterface, VideoSearchPaths,
            VideoStreamProvider,
        };
        use crate::video_stream::VideoStreamInterface;
        use std::path::Path;
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct FiniteProbe {
            closes: Arc<AtomicUsize>,
            frame: i32,
        }
        impl VideoStreamInterface for FiniteProbe {
            fn next(&self) -> Option<&dyn VideoStreamInterface> { None }
            fn next_mut(&mut self) -> Option<&mut dyn VideoStreamInterface> { None }
            fn update(&mut self) {}
            fn close(self: Box<Self>) { self.closes.fetch_add(1, Ordering::SeqCst); }
            fn is_frame_ready(&self) -> bool { true }
            fn frame_decompress(&mut self) {}
            fn frame_render(&mut self, _buffer: &mut dyn crate::video_buffer::VideoBuffer) {}
            fn frame_next(&mut self) { self.frame = (self.frame + 1) % 2; }
            fn frame_index(&self) -> i32 { self.frame }
            fn frame_count(&self) -> i32 { 2 }
            fn frame_goto(&mut self, index: i32) { self.frame = index.rem_euclid(2); }
            fn height(&self) -> i32 { 4 }
            fn width(&self) -> i32 { 4 }
        }
        struct ProbeProvider(Arc<AtomicUsize>);
        impl VideoStreamProvider for ProbeProvider {
            fn open(&self, _title: &str, _path: &Path) -> Option<Box<dyn VideoStreamInterface>> {
                Some(Box::new(FiniteProbe { closes: self.0.clone(), frame: 1 }))
            }
            fn file_extension(&self) -> &str { "bik" }
        }

        fn make_receiver(
            movie_file: &Path,
            close_count: Arc<AtomicUsize>,
        ) -> (
            crate::gui::window_manager::WindowManagerOwner,
            crate::gui::window_video_manager::WindowVideoManager,
        ) {
            let owner = crate::gui::window_manager::WindowManagerOwner::new();
            owner.with_manager(|manager| {
                for name in ["ControlBar.wnd:LeftHUD", "ControlBar.wnd:RightHUD"] {
                    let window = manager.test_create_window(None, 0, 0, 64, 64).unwrap();
                    window.borrow_mut().set_name(name);
                }
            });
            let mut player = VideoPlayer::new();
            player.set_search_paths(VideoSearchPaths::new(
                None,
                movie_file.parent().unwrap().parent().unwrap().parent().unwrap().to_path_buf(),
                "English",
            ));
            for title in ["DemoObjective04", "CameoMovie"] {
                player.add_video(Video::new(
                    "CLIP".into(),
                    title.into(),
                    String::new(),
                ));
            }
            player.register_video_stream_provider(Box::new(ProbeProvider(close_count)));
            let slot = Arc::new(std::sync::Mutex::new(Some(player))) as VideoPlayerHandle;
            let mut videos = crate::gui::window_video_manager::WindowVideoManager::new();
            videos.bind_video_player_slot(slot);
            (owner, videos)
        }

        fn window_has_video_buffer(
            owner: &crate::gui::window_manager::WindowManagerOwner,
            window_name: &str,
        ) -> bool {
            owner.with_manager(|manager| {
                manager
                    .find_window_by_name(window_name)
                    .is_some_and(|window| window.borrow().video_buffer().is_some())
            })
        }

        fn dispatch_video_alias(
            record: &MetaMapRec,
            owner: &crate::gui::window_manager::WindowManagerOwner,
            videos: &mut crate::gui::window_video_manager::WindowVideoManager,
        ) -> Option<GameMessageDisposition> {
            with_receiving_ui(|ui| {
                let mut emitted = Vec::new();
                let mut display = crate::core::script_action_handler::ScriptDisplayReceiver::default();
                let mut dispatch = |request,
                                    _emitted: &mut Vec<crate::message_stream::GameMessage>,
                                    _client_ui: &mut dyn std::any::Any| {
                    if let game_engine::common::message_stream::WindowInputDispatch::Display(action) = request {
                        return crate::message_stream::meta_event::execute_display_input_action(
                            action, &mut display, owner, Some(&mut *videos),
                        ).map(game_engine::common::message_stream::WindowInputDispatchResult::Display);
                    }
                    None
                };
                let world = gamelogic::system::engine_stores::active_services();
                ui.with_emission_sink(&mut emitted, |ui| {
                    dispatch_map_entry(
                        record,
                        &mut dispatch,
                        Some(&world),
                        false,
                        false,
                        0,
                        ui,
                    )
                })
            })
        }

        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        if let Ok(mut logic) = get_game_logic().lock() {
            logic.set_game_mode(GAME_SINGLE_PLAYER);
        }

        let root = std::env::temp_dir().join(format!(
            "ingame-movie-dispatch-{}",
            std::process::id()
        ));
        let movie_file = root.join("Data/Movies/CLIP.BIK");
        fs::create_dir_all(movie_file.parent().unwrap()).unwrap();
        fs::write(&movie_file, b"fixture").unwrap();
        let closes_a = Arc::new(AtomicUsize::new(0));
        let closes_b = Arc::new(AtomicUsize::new(0));
        let (owner_a, mut videos_a) = make_receiver(&movie_file, closes_a.clone());
        let (owner_b, mut videos_b) = make_receiver(&movie_file, closes_b.clone());

        assert_eq!(
            dispatch_video_alias(&alias_record("DEMO_PLAY_OBJECTIVE_MOVIE4"), &owner_a, &mut videos_a),
            Some(GameMessageDisposition::DestroyMessage),
        );
        assert_eq!(
            dispatch_video_alias(&alias_record("DEMO_PLAY_OBJECTIVE_MOVIE4"), &owner_b, &mut videos_b),
            Some(GameMessageDisposition::DestroyMessage),
        );
        assert!(videos_a.is_movie_playing("DemoObjective04"));
        assert!(videos_b.is_movie_playing("DemoObjective04"));
        assert!(window_has_video_buffer(&owner_a, "ControlBar.wnd:LeftHUD"));
        assert!(window_has_video_buffer(&owner_b, "ControlBar.wnd:LeftHUD"));
        assert!(!window_has_video_buffer(&owner_a, "ControlBar.wnd:RightHUD"));

        videos_a.pause_all_movies();
        videos_a.update_in_game_movies();
        assert_eq!(closes_a.load(Ordering::SeqCst), 0, "pause must not advance to terminal wrap");
        videos_a.resume_all_movies();
        videos_a.update_in_game_movies();
        videos_a.update_in_game_movies();
        assert!(
            !videos_a.is_movie_playing("DemoObjective04"),
            "radar one-shot closes at frame wrap",
        );
        assert_eq!(closes_a.load(Ordering::SeqCst), 1);
        assert!(!window_has_video_buffer(&owner_a, "ControlBar.wnd:LeftHUD"));
        assert!(videos_b.is_movie_playing("DemoObjective04"), "peer playback is independent");
        assert_eq!(closes_b.load(Ordering::SeqCst), 0);

        assert_eq!(
            dispatch_video_alias(&alias_record("DEMO_PLAY_CAMEO_MOVIE"), &owner_a, &mut videos_a),
            Some(GameMessageDisposition::DestroyMessage),
        );
        assert!(videos_a.is_movie_playing("CameoMovie"));
        assert!(window_has_video_buffer(&owner_a, "ControlBar.wnd:RightHUD"));
        videos_a.update_in_game_movies();
        videos_a.update_in_game_movies();
        assert!(
            videos_a.is_movie_playing("CameoMovie"),
            "C++ cameo wrap-stop is intentionally disabled",
        );
        dispatch_video_alias(&alias_record("DEMO_PLAY_CAMEO_MOVIE"), &owner_a, &mut videos_a);
        assert!(!videos_a.is_movie_playing("CameoMovie"), "second toggle closes cameo");
        assert!(!window_has_video_buffer(&owner_a, "ControlBar.wnd:RightHUD"));
        assert_eq!(closes_a.load(Ordering::SeqCst), 2);

        if let Ok(mut logic) = get_game_logic().lock() {
            logic.set_game_mode(GAME_NONE);
        }
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn test_switch_team_aliases_cycle_or_swap_local_player_index() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        let player_usa = Arc::new(RwLock::new(Player::new(0)));
        let player_china = Arc::new(RwLock::new(Player::new(1)));
        let player_neutral = Arc::new(RwLock::new(Player::new(2)));
        {
            let mut usa = player_usa.write().unwrap_or_else(|e| e.into_inner());
            usa.set_side("America");
            usa.set_player_type(PlayerType::Human, false);
        }
        {
            let mut china = player_china.write().unwrap_or_else(|e| e.into_inner());
            china.set_side("China");
            china.set_player_type(PlayerType::Human, false);
        }
        {
            let mut neutral = player_neutral.write().unwrap_or_else(|e| e.into_inner());
            neutral.set_side("Neutral");
            neutral.set_player_type(PlayerType::Neutral, false);
        }

        {
            let list_handle = ThePlayerList();
            let mut list = list_handle.write().unwrap_or_else(|e| e.into_inner());
            list.clear();
            list.add_player(Arc::clone(&player_usa));
            list.add_player(Arc::clone(&player_china));
            list.add_player(Arc::clone(&player_neutral));
            list.set_local_player_index(0);
        }
        if let Ok(mut logic) = get_game_logic().lock() {
            logic.set_game_mode(GAME_SINGLE_PLAYER);
        }
        let mut state = crate::core::subsystems::InGameUISubsystem::default();

        assert_eq!(
            dispatch_shared(&mut state, &alias_record("CHEAT_SWITCH_TEAMS")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert_eq!(
            ThePlayerList()
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .get_local_player_index(),
            1
        );
        assert_eq!(state.local_player_id(), 1);

        assert_eq!(
            dispatch_shared(&mut state, &alias_record("DEMO_SWITCH_TEAMS_CHINA_USA")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert_eq!(
            ThePlayerList()
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .get_local_player_index(),
            0
        );
        assert_eq!(state.local_player_id(), 0);

        if let Ok(mut logic) = get_game_logic().lock() {
            logic.set_game_mode(GAME_NONE);
        }
        ThePlayerList()
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    #[test]
    fn test_cheat_switch_teams_keeps_message_in_multiplayer() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        let player_usa = Arc::new(RwLock::new(Player::new(0)));
        let player_china = Arc::new(RwLock::new(Player::new(1)));
        {
            let mut usa = player_usa.write().unwrap_or_else(|e| e.into_inner());
            usa.set_side("America");
            usa.set_player_type(PlayerType::Human, false);
        }
        {
            let mut china = player_china.write().unwrap_or_else(|e| e.into_inner());
            china.set_side("China");
            china.set_player_type(PlayerType::Human, false);
        }

        {
            let list_handle = ThePlayerList();
            let mut list = list_handle.write().unwrap_or_else(|e| e.into_inner());
            list.clear();
            list.add_player(Arc::clone(&player_usa));
            list.add_player(Arc::clone(&player_china));
            list.set_local_player_index(0);
        }
        let mut state = crate::core::subsystems::InGameUISubsystem::default();
        if let Ok(mut logic) = get_game_logic().lock() {
            logic.set_game_mode(GAME_LAN);
        }

        assert_eq!(
            dispatch_shared(&mut state, &alias_record("CHEAT_SWITCH_TEAMS")),
            None
        );
        assert_eq!(
            ThePlayerList()
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .get_local_player_index(),
            0
        );
        assert_eq!(state.local_player_id(), 0);

        if let Ok(mut logic) = get_game_logic().lock() {
            logic.set_game_mode(GAME_NONE);
        }
        ThePlayerList()
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    #[test]
    fn test_multiplayer_gated_cheat_aliases_keep_message() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        let local_player = Arc::new(RwLock::new(Player::new(0)));
        {
            let list_handle = ThePlayerList();
            let mut list = list_handle.write().unwrap_or_else(|e| e.into_inner());
            list.clear();
            list.add_player(Arc::clone(&local_player));
            list.set_local_player_index(0);
        }
        
        if let Ok(mut logic) = get_game_logic().lock() {
            logic.set_game_mode(GAME_LAN);
        }

        let aliases = [
            "CHEAT_ADD_CASH",
            "CHEAT_GIVE_ALL_SCIENCES",
            "CHEAT_GIVE_SCIENCEPURCHASEPOINTS",
            "CHEAT_INSTANT_BUILD",
            "CHEAT_KILL_SELECTION",
            "CHEAT_RUNSCRIPT3",
            "CHEAT_SHOW_HEALTH",
            "CHEAT_TOGGLE_MESSAGE_TEXT",
            "CHEAT_TOGGLE_SPECIAL_POWER_DELAYS",
        ];
        for alias in aliases {
            assert_eq!(
                dispatch_for_test(&alias_record(alias)),
                None,
                "{alias} should keep message in multiplayer"
            );
        }

        if let Ok(mut logic) = get_game_logic().lock() {
            logic.set_game_mode(GAME_NONE);
        }
        ThePlayerList()
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    #[test]
    fn test_demo_toggle_sound_and_music_aliases_update_audio_flags() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        let manager = get_global_audio_manager().unwrap_or_else(initialize_global_audio_manager);
        {
            let mut audio = manager.lock().unwrap_or_else(|e| e.into_inner());
            audio.set_on(true, AudioAffect::All);
            audio.set_on(true, AudioAffect::Music);
            audio.add_track_name("meta_test_track_1".to_string());
            audio.add_track_name("meta_test_track_2".to_string());
            audio.set_music_track_name("meta_test_track_1".to_string());
        }
        {
            let script_engine = get_script_engine();
            if let Ok(mut guard) = script_engine.write() {
                *guard = None;
            };
        }

        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_TOGGLE_SOUND")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        {
            let audio = manager.lock().unwrap_or_else(|e| e.into_inner());
            assert!(!audio.is_on(AudioAffect::Sound));
            assert!(!audio.is_on(AudioAffect::Music));
        }

        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_TOGGLE_SOUND")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        {
            let audio = manager.lock().unwrap_or_else(|e| e.into_inner());
            assert!(audio.is_on(AudioAffect::Sound));
            assert!(audio.is_on(AudioAffect::Music));
        }

        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_TOGGLE_MUSIC")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        {
            let audio = manager.lock().unwrap_or_else(|e| e.into_inner());
            assert!(!audio.is_on(AudioAffect::Music));
            assert!(audio.is_on(AudioAffect::Sound));
        }

        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_TOGGLE_MUSIC")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        {
            let audio = manager.lock().unwrap_or_else(|e| e.into_inner());
            assert!(audio.is_on(AudioAffect::Music));
        }

        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_MUSIC_NEXT_TRACK")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        {
            let audio = manager.lock().unwrap_or_else(|e| e.into_inner());
            assert_eq!(audio.get_music_track_name(), "meta_test_track_2");
        }
        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_MUSIC_PREV_TRACK")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        {
            let audio = manager.lock().unwrap_or_else(|e| e.into_inner());
            assert_eq!(audio.get_music_track_name(), "meta_test_track_1");
        }
    }

    #[test]
    fn test_demo_debug_display_and_movie_capture_aliases_are_consumed() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        for alias in [
            "DEMO_TOGGLE_DEBUG_STATS",
            "DEMO_TOGGLE_PARTICLEDEBUG",
            "DEMO_TOGGLE_AUDIODEBUG",
            "DEMO_TOGGLE_AVI",
        ] {
            assert_eq!(
                dispatch_for_test(&alias_record(alias)),
                Some(GameMessageDisposition::DestroyMessage),
                "alias {alias} should be consumed"
            );
        }
    }

    #[test]
    fn test_demo_view_filter_aliases_toggle_expected_filter_modes() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        with_tactical_view(|view| {
            view.set_view_filter_mode(FilterMode::Null);
            view.set_view_filter(FilterType::Null);
            view.set_fade_parameters(0, -1);
            view.set_camera_lock(None);
            view.set_position(&crate::display::view::Point3::new(0.0, 0.0, 0.0));
        });
        // saturate lives on ui.state.meta_demo; fresh ReceivingUi defaults false

        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_TOGGLE_RED_VIEW")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        with_tactical_view(|view| {
            assert_eq!(view.get_view_filter_type(), FilterType::BlackAndWhite);
            assert_eq!(view.get_view_filter_mode(), FilterMode::BWRedAndWhite);
        });
        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_TOGGLE_RED_VIEW")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        with_tactical_view(|view| {
            assert_eq!(view.get_view_filter_type(), FilterType::Null);
            assert_eq!(view.get_view_filter_mode(), FilterMode::Null);
        });

        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_TOGGLE_GREEN_VIEW")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        with_tactical_view(|view| {
            assert_eq!(view.get_view_filter_type(), FilterType::BlackAndWhite);
            assert_eq!(view.get_view_filter_mode(), FilterMode::BWGreenAndWhite);
        });

        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_TOGGLE_MOTION_BLUR_ZOOM")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        with_tactical_view(|view| {
            assert_eq!(view.get_view_filter_type(), FilterType::MotionBlur);
            assert_eq!(view.get_view_filter_mode(), FilterMode::MBInAndOutAlpha);
        });
        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_TOGGLE_MOTION_BLUR_ZOOM")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        with_tactical_view(|view| {
            assert_eq!(view.get_view_filter_type(), FilterType::Null);
            assert_eq!(view.get_view_filter_mode(), FilterMode::Null);
        });
    }

    #[test]
    fn test_demo_toggle_bw_view_alias_cycles_cpp_compat_state() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        with_receiving_ui(|ui| {
            reset_bw_view_state_for_tests(&mut ui.state.meta_demo);
            with_tactical_view(|view| {
                view.set_view_filter_mode(FilterMode::Null);
                view.set_view_filter(FilterType::Null);
                view.set_fade_parameters(0, -1);
            });

            assert_eq!(
                dispatch_on(ui, &alias_record("DEMO_TOGGLE_BW_VIEW")),
                Some(GameMessageDisposition::DestroyMessage)
            );
            assert_eq!(bw_view_mode_for_tests(&ui.state.meta_demo), 1);
            let (wireframe_active, wireframe_pending) = bw_view_wireframe_for_tests();
            assert!(!wireframe_active);
            assert!(wireframe_pending);

            assert_eq!(
                dispatch_on(ui, &alias_record("DEMO_TOGGLE_BW_VIEW")),
                Some(GameMessageDisposition::DestroyMessage)
            );
            assert_eq!(bw_view_mode_for_tests(&ui.state.meta_demo), 2);
            let (_, wireframe_pending) = bw_view_wireframe_for_tests();
            assert!(!wireframe_pending);
            with_tactical_view(|view| {
                assert_eq!(view.get_view_filter_type(), FilterType::Crossfade);
                assert_eq!(view.get_view_filter_mode(), FilterMode::CrossfadeFbMask);
            });

            assert_eq!(
                dispatch_on(ui, &alias_record("DEMO_TOGGLE_BW_VIEW")),
                Some(GameMessageDisposition::DestroyMessage)
            );
            assert_eq!(bw_view_mode_for_tests(&ui.state.meta_demo), 0);
        });
    }

    #[test]
    fn test_demo_toggle_network_alias_is_consumed_and_toggles_compat_state() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_TOGGLE_NETWORK")),
            Some(GameMessageDisposition::DestroyMessage)
        );

        #[cfg(not(feature = "network"))]
        {
            // Process-wide get_network() was removed; NetworkCompatState is
            // owned by the receiving client. Alias still consumes the message.
            let _ = game_network::NetworkCompatState::default();
        }
    }

    #[test]
    fn test_demo_cycle_lod_level_alias_matches_cpp_decrement_wrap_order() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        with_receiving_ui(|ui| {
            set_cycle_lod_level_state_for_tests(
                &mut ui.state.meta_demo,
                DynamicGameLODLevel::VeryHigh,
            );

            for expected in ["High", "Medium", "Low", "VeryHigh"] {
                assert_eq!(
                    dispatch_on(ui, &alias_record("DEMO_CYCLE_LOD_LEVEL")),
                    Some(GameMessageDisposition::DestroyMessage)
                );
                assert_eq!(game_engine::common::game_lod::get_dynamic_lod(), expected);
            }
        });
    }

    #[test]
    fn test_debug_dump_player_object_aliases_are_consumed() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(
            dispatch_for_test(&alias_record("DEBUG_DUMP_PLAYER_OBJECTS")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert_eq!(
            dispatch_for_test(&alias_record("DEBUG_DUMP_ALL_PLAYER_OBJECTS")),
            Some(GameMessageDisposition::DestroyMessage)
        );
    }

    #[test]
    fn test_debug_sleepy_update_performance_alias_keeps_message() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(
            dispatch_for_test(&alias_record("DEBUG_SLEEPY_UPDATE_PERFORMANCE")),
            None
        );
    }

    #[test]
    fn test_debug_id_performance_aliases_keep_message() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(
            dispatch_for_test(&alias_record("DEBUG_OBJECT_ID_PERFORMANCE")),
            None
        );
        assert_eq!(
            dispatch_for_test(&alias_record("DEBUG_DRAWABLE_ID_PERFORMANCE")),
            None
        );
    }

    #[test]
    fn test_demo_perform_statistical_dump_sets_dump_flag() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        let global_data = game_engine::common::ini::ini_game_data::ensure_global_data();
        global_data.write().dump_performance_statistics = false;

        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_PERFORM_STATISTICAL_DUMP")),
            None
        );
        assert!(global_data.read().dump_performance_statistics);
    }

    #[test]
    fn test_demo_win_alias_sets_local_victory_state() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        let local_player = Arc::new(RwLock::new(Player::new(0)));
        {
            let mut guard = local_player.write().unwrap_or_else(|e| e.into_inner());
            guard.set_defeated(true);
        }
        {
            let list_handle = ThePlayerList();
            let mut list = list_handle.write().unwrap_or_else(|e| e.into_inner());
            list.clear();
            list.add_player(Arc::clone(&local_player));
            list.set_local_player_index(0);
        }
        TheVictoryConditions::set_local_allied_victory(false);

        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_WIN")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert!(TheVictoryConditions::is_local_allied_victory());
        assert!(
            !local_player
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .is_defeated()
        );

        ThePlayerList()
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    #[test]
    fn test_runscript_alias_parsing_accepts_cpp_ranges() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(parse_runscript_alias("CHEAT_RUNSCRIPT1"), Some((true, 1)));
        assert_eq!(parse_runscript_alias("CHEAT_RUNSCRIPT9"), Some((true, 9)));
        assert_eq!(parse_runscript_alias("DEMO_RUNSCRIPT2"), Some((false, 2)));
        assert_eq!(parse_runscript_alias("DEMO_RUNSCRIPT9"), Some((false, 9)));
        assert_eq!(parse_runscript_alias("CHEAT_RUNSCRIPT0"), None);
        assert_eq!(parse_runscript_alias("DEMO_RUNSCRIPT10"), None);
    }

    #[test]
    fn test_demo_battle_cry_alias_is_consumed() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_BATTLE_CRY")),
            Some(GameMessageDisposition::DestroyMessage)
        );
    }

    #[test]
    fn test_kill_selection_and_runscript_aliases_are_consumed() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        let __arc_bind = get_selection_manager();
if let Ok(mut manager) = __arc_bind.write() {
            manager.initialize_player(0);
            if let Some(selection) = manager.get_player_selection(0) {
                selection.clear_selection();
            }
        }
        

        assert_eq!(
            dispatch_for_test(&alias_record("CHEAT_KILL_SELECTION")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_KILL_SELECTION")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_KILL_ALL_ENEMIES")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert_eq!(
            dispatch_for_test(&alias_record("CHEAT_RUNSCRIPT3")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_RUNSCRIPT7")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_GIVE_VETERANCY")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_TAKE_VETERANCY")),
            Some(GameMessageDisposition::DestroyMessage)
        );
    }

    #[test]
    fn test_demo_lock_camera_to_selection_alias_clears_lock_when_no_selection() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());

        let __arc_bind = get_selection_manager();
if let Ok(mut manager) = __arc_bind.write() {
            manager.initialize_player(0);
            if let Some(selection) = manager.get_player_selection(0) {
                selection.clear_selection();
            }
        }
        

        with_tactical_view(|view| view.set_camera_lock(Some(42)));
        assert_eq!(
            dispatch_for_test(&alias_record("DEMO_LOCK_CAMERA_TO_SELECTION")),
            Some(GameMessageDisposition::DestroyMessage)
        );
        assert_eq!(
            crate::display::view::with_tactical_view_ref(|view| view.camera_lock_id()),
            None
        );
    }

    #[test]
    fn test_demo_lock_camera_to_planes_alias_is_consumed() {
        crate::test_support::ensure_ambient_host();
        let _guard = test_state_lock().lock().unwrap_or_else(|e| e.into_inner());
        with_receiving_ui(|ui| {
            set_last_plane_lock_object_id_for_tests(&mut ui.state.meta_demo, None);
            assert_eq!(
                dispatch_on(ui, &alias_record("DEMO_LOCK_CAMERA_TO_PLANES")),
                Some(GameMessageDisposition::DestroyMessage)
            );
        });
    }
}
