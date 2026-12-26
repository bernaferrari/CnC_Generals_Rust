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
                (false, "GUI:DetailsSetToLowest x2".into()),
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
            assert_eq!(ui.drain_hud_messages(), ["GUI:DetailsSetToLowest x2"]);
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
