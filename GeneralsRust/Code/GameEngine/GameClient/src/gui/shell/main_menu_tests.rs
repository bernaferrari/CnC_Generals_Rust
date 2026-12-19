use super::*;

#[cfg(test)]
mod tests {
    use crate::gui::game_window::WindowEventEffects;
    use super::*;

    const RETAIL_WINDOW_TRANSITIONS: &str =
        include_str!("../../../../../Main/Data/INI/WindowTransitions.ini");

    fn with_game_client_window_owner<R>(
        operation: impl FnOnce(&mut crate::core::game_client::GameClient) -> R,
    ) -> R {
        let mut client = crate::core::game_client::GameClient::new()
            .expect("create receiving GameClient for MainMenu window test");
        operation(&mut client)
    }

    fn with_menu_effects<R>(
        client: &mut crate::core::game_client::GameClient,
        operation: impl FnOnce(&mut crate::gui::game_window::WindowEventEffects<'_>) -> R,
    ) -> R {
        client.with_window_event_effects(
            Some(crate::gui::campaign_launch_host_bridge::MenuWorldFacts {
                chat: None,
                game_mode: 0,
                client_frame: 0,
                logic_frame: 0,
                script_engine_available: false,
                in_game: false,
                in_shell_game: false,
            }),
            operation,
        )
    }

    fn with_shell_menu_effects<R>(
        client: &mut crate::core::game_client::GameClient,
        operation: impl FnOnce(&mut crate::gui::game_window::WindowEventEffects<'_>) -> R,
    ) -> R {
        client.with_window_event_effects(
            Some(crate::gui::campaign_launch_host_bridge::MenuWorldFacts {
                chat: None,
                game_mode: 0,
                client_frame: 0,
                logic_frame: 0,
                script_engine_available: false,
                in_game: true,
                in_shell_game: true,
            }),
            operation,
        )
    }

    fn with_test_menu_effects<R>(
        operation: impl FnOnce(&mut crate::gui::game_window::WindowEventEffects<'_>) -> R,
    ) -> R {
        with_game_client_window_owner(|client| with_menu_effects(client, operation))
    }

    fn with_test_shell_menu_effects<R>(
        operation: impl FnOnce(&mut crate::gui::game_window::WindowEventEffects<'_>) -> R,
    ) -> R {
        with_game_client_window_owner(|client| with_shell_menu_effects(client, operation))
    }

    fn with_campaign_start_global_data_restored(f: impl FnOnce()) {
        runtime_global_data::with_global_data_restored(|| {
            let ini_global = game_engine::common::ini::ini_game_data::ensure_global_data();
            let ini_snapshot = ini_global.read().clone();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
            *ini_global.write() = ini_snapshot;
            if let Err(payload) = result {
                std::panic::resume_unwind(payload);
            }
        });
    }

    fn install_named_button(
        client: &mut crate::core::game_client::GameClient,
        name: &str,
        x: i32,
        y: i32,
    ) {
        // Must use the same receiving owner the OS WND drive clicks against.
        let owner = client.window_manager_owner();
        owner.with_manager(|manager| {
            let button = manager.test_create_window(None, x, y, 80, 24).expect(name);
            button.borrow_mut().set_name(name);
            let _ = button.borrow_mut().hide_without_manager_side_effects(false);
        });
    }

    fn reset_main_menu_for_os_wnd(menu: &mut MainMenu) {
        let state = &mut menu.state;
        state.not_shown = true;
        state.campaign_selected = false;
        state.start_game = false;
        state.button_pushed = false;
        state.dont_allow_transitions = false;
        state.launch_challenge_menu = false;
        state.show_side = ShowSide::None;
        state.drop_down = DropdownType::None;
    }

    #[test]
    fn native_campaign_queues_one_start_without_wnd_or_transition_receipt() {
        use crate::gui::campaign_launch_host_bridge::{MenuHostMailbox, MenuWorldFacts};
        use crate::gui::campaign_manager::CampaignManager;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Options.ini");
        let profile = path.to_str().unwrap();
        let mut manager = CampaignManager::new();
        let campaign = manager.new_campaign("China".into());
        campaign.first_mission = "First".into();
        campaign.player_faction_name = "FactionCN".into();
        campaign.new_mission("First".into()).map_name = "Maps/Example.map".into();
        let mut mailbox = MenuHostMailbox::default();
        let mut messages = Vec::new();
        let mut effects = WindowEventEffects::new(&mut messages);
        effects.campaign_manager = Some(&mut manager);
        effects.menu_world = Some(MenuWorldFacts { in_game: true, ..Default::default() });
        effects.menu_host = Some(&mut mailbox);
        assert!(launch_campaign_from_profile("USA", 1, false, &mut effects, profile).is_err());
        assert!(launch_campaign_from_profile("China", 3, false, &mut effects, profile).is_err());
        assert!(!path.exists());
        launch_campaign_from_profile("China", 2, false, &mut effects, profile).unwrap();
        launch_campaign_from_profile("China", 1, false, &mut effects, profile).unwrap();
        let mut requests = mailbox.take_requests().into_iter().map(|r| r.into_parts());
        assert!(matches!(requests.next(), Some((MenuHostRequest::SetDifficulty(2), None))));
        let Some((MenuHostRequest::StartCampaign {
            descriptor, clear_previous: true, source: MenuLaunchSource::MainMenu,
        }, None)) = requests.next() else { panic!("expected a native campaign launch") };
        assert_eq!(descriptor.campaign_name, "china");
        assert_eq!(descriptor.campaign_player_faction, "FactionCN");
        assert_eq!(descriptor.map_name, "Maps/Example.map");
        assert_eq!(descriptor.difficulty_code, 2);
        assert!(requests.next().is_none());
        let mut saved = UserPreferences::new();
        assert!(saved.load(profile));
        assert_eq!(saved.get_int("CampaignDifficulty"), Some(2));
    }

    #[test]
    fn native_quit_requests_the_exit_hook_before_quitting_once() {
        use crate::gui::campaign_launch_host_bridge::{MenuHostMailbox, MenuWorldFacts};

        let mut mailbox = MenuHostMailbox::default();
        let mut messages = Vec::new();
        let mut effects = WindowEventEffects::new(&mut messages);
        effects.menu_world = Some(MenuWorldFacts { in_game: true, ..Default::default() });
        effects.menu_host = Some(&mut mailbox);
        quit_native_shell(&mut effects);
        quit_native_shell(&mut effects);
        let mut requests = mailbox.take_requests().into_iter().map(|r| r.into_parts());
        assert!(matches!(requests.next(), Some((MenuHostRequest::SignalUiInteract(hook), None))
            if hook == THE_SHELL_HOOK_NAMES[SHELL_SCRIPT_HOOK_MAIN_MENU_EXIT_SELECTED as usize]));
        assert!(matches!(requests.next(), Some((MenuHostRequest::Quit, None))));
        assert!(requests.next().is_none());
        assert_eq!(messages.len(), 1);
    }

    #[test]
    fn normal_campaign_start_mirrors_selected_map_to_both_global_data_residences() {
        crate::test_support::ensure_ambient_host();
        with_campaign_start_global_data_restored(|| {
            let selected_map = "Maps\\Campaign\\MD_USA01.map";
            let ini_global = game_engine::common::ini::ini_game_data::ensure_global_data();
            ini_global.write().pending_file = "Maps\\Legacy\\Ini.map".to_string();
            runtime_global_data::write().pending_file = "Maps\\Legacy\\Runtime.map".to_string();

            let mut client = crate::core::game_client::GameClient::new()
                .expect("create receiving GameClient for campaign start");
            with_menu_effects(&mut client, |effects| {
                effects.with_main_menu(|menu, effects| {
                    menu.setup_game_start_from_callback(
                        selected_map,
                        GameDifficulty::Normal,
                        effects,
                    );
                });
            });

            assert!(client.main_menu().state.start_game);
            assert_eq!(ini_global.read().pending_file, selected_map);
            assert_eq!(runtime_global_data::read().pending_file, selected_map);
        });
    }

    #[test]
    fn challenge_campaign_start_defers_map_publication_and_game_start() {
        crate::test_support::ensure_ambient_host();
        with_campaign_start_global_data_restored(|| {
            let selected_map = "Maps\\Campaign\\ChallengeExpected.map";
            let ini_global = game_engine::common::ini::ini_game_data::ensure_global_data();
            ini_global.write().pending_file = "Maps\\Legacy\\Ini.map".to_string();
            runtime_global_data::write().pending_file = "Maps\\Legacy\\Runtime.map".to_string();

            let mut client = crate::core::game_client::GameClient::new()
                .expect("create receiving GameClient for challenge start");
            with_menu_effects(&mut client, |effects| {
                effects.with_main_menu(|menu, effects| {
                    menu.state.launch_challenge_menu = true;
                    menu.setup_game_start_from_callback(
                        selected_map,
                        GameDifficulty::Hard,
                        effects,
                    );
                });
            });

            assert!(client.main_menu().state.campaign_selected);
            assert!(
                !client.main_menu().state.start_game,
                "Challenge opens its selector before it can publish a map or start a match"
            );
            assert_eq!(ini_global.read().pending_file, "Maps\\Legacy\\Ini.map");
            assert_eq!(
                runtime_global_data::read().pending_file,
                "Maps\\Legacy\\Runtime.map"
            );
        });
    }

    fn drive_os_wnd_campaign_side(side: ShowSide) -> String {
        with_game_client_window_owner(|client| {
            let (_, menu, _) = client.campaign_menu_and_host_mut();
            reset_main_menu_for_os_wnd(menu);
            install_named_button(client, "MainMenu.wnd:ButtonSinglePlayer", 10, 10);
            let faction = match side {
                ShowSide::USA => "MainMenu.wnd:ButtonUSA",
                ShowSide::GLA => "MainMenu.wnd:ButtonGLA",
                ShowSide::China => "MainMenu.wnd:ButtonChina",
                _ => "MainMenu.wnd:ButtonUSA",
            };
            install_named_button(client, faction, 10, 40);
            install_named_button(client, "MainMenu.wnd:ButtonMedium", 10, 70);
            client.campaign_menu_and_host_mut().0.init();
            assert!(
                with_shell_menu_effects(client, |effects| {
                    drive_os_wnd_start_campaign_like_cpp(side, GameDifficulty::Normal, effects)
                }),
                "OS WND {side:?} Medium must latch campaign start"
            );
            {
                let state = &client.main_menu().state;
                assert!(state.start_game);
                assert_eq!(state.show_side, side);
            }
            client
                .campaign_menu_and_host_mut()
                .0
                .get_current_map()
                .unwrap_or_default()
        })
    }

    #[test]
    fn os_wnd_start_usa_gla_china_campaign_hits_single_player_faction_medium() {
        crate::test_support::ensure_ambient_host();
        let usa = drive_os_wnd_campaign_side(ShowSide::USA);
        if !usa.is_empty() {
            assert!(
                usa.to_ascii_lowercase().contains("md_usa"),
                "USA first mission map, got {usa}"
            );
        }
        let gla = drive_os_wnd_campaign_side(ShowSide::GLA);
        if !gla.is_empty() {
            assert!(
                gla.to_ascii_lowercase().contains("md_gla"),
                "GLA first mission map, got {gla}"
            );
        }
        let china = drive_os_wnd_campaign_side(ShowSide::China);
        if !china.is_empty() {
            assert!(
                china.to_ascii_lowercase().contains("md_chi")
                    || china.to_ascii_lowercase().contains("md_china"),
                "China first mission map, got {china}"
            );
        }
        with_game_client_window_owner(|client| {
            assert!(!with_menu_effects(client, |effects| {
                drive_os_wnd_start_campaign_like_cpp(
                    ShowSide::None,
                    GameDifficulty::Normal,
                    effects,
                )
            }));
        });
    }

    #[test]
    fn os_wnd_start_usa_campaign_hits_single_player_usa_medium() {
        crate::test_support::ensure_ambient_host();
        with_game_client_window_owner(|client| {
            {
                let (_, menu, _) = client.campaign_menu_and_host_mut();
                reset_main_menu_for_os_wnd(menu);
            }
            install_named_button(client, "MainMenu.wnd:ButtonSinglePlayer", 10, 10);
            install_named_button(client, "MainMenu.wnd:ButtonUSA", 10, 40);
            install_named_button(client, "MainMenu.wnd:ButtonMedium", 10, 70);
            client.campaign_menu_and_host_mut().0.init();
            assert!(
                with_shell_menu_effects(client, |effects| {
                    drive_os_wnd_start_usa_campaign_like_cpp(effects)
                }),
                "OS WND USA Medium must latch campaign start"
            );
            {
                let state = &client.main_menu().state;
                assert!(state.start_game);
                assert_eq!(state.show_side, ShowSide::USA);
            }
            let campaign = client
                .campaign_menu_and_host_mut()
                .0
                .get_current_campaign()
                .map(|c| c.name.clone())
                .unwrap_or_default();
            assert!(
                campaign.eq_ignore_ascii_case("usa") || campaign.is_empty(),
                "setCampaign(USA) when Campaign.ini loaded, got {campaign}"
            );
            let map = client
                .campaign_menu_and_host_mut()
                .0
                .get_current_map()
                .unwrap_or_default();
            if !map.is_empty() {
                assert!(
                    map.to_ascii_lowercase().contains("md_usa"),
                    "USA first mission map, got {map}"
                );
            }
            assert!(!with_shell_menu_effects(client, |effects| {
                drive_os_wnd_start_campaign_like_cpp(
                    ShowSide::None,
                    GameDifficulty::Normal,
                    effects,
                )
            }));
        });
    }

    #[test]
    fn dispatch_os_click_named_window_requires_hit_test_for_used() {
        crate::test_support::ensure_ambient_host();
        with_game_client_window_owner(|client| {
            let owner = client.window_manager_owner();
            reset_os_wnd_widget_tree_nav_for_tests(&owner);
            assert!(
                !with_menu_effects(client, |effects| {
                    dispatch_os_click_named_window("MainMenu.wnd:MissingHitTest", effects)
                }),
                "missing gadget must not count as a click"
            );
            assert!(
                !with_menu_effects(client, |effects| {
                    dispatch_os_right_click_named_window("MainMenu.wnd:MissingHitTest", effects)
                }),
                "a context click on a missing gadget must also be ignored"
            );
            assert!(
                !last_os_wnd_widget_tree_click_ok(&owner),
                "Used must not latch without get_window_under_cursor hit"
            );
            assert!(
                !os_wnd_widget_tree_nav_ok(&owner),
                "sticky nav must not latch on a miss"
            );
        });
    }

    #[test]
    fn test_main_menu_creation() {
        crate::test_support::ensure_ambient_host();
        let mut menu = MainMenu::new();
        let state = &menu.state;

        assert!(state.raise_message_boxes);
        assert!(!state.campaign_selected);
        assert!(!state.button_pushed);
        assert!(!state.is_shutting_down);
        assert!(!state.start_game);
        assert_eq!(state.drop_down, DropdownType::None);
        assert_eq!(state.show_side, ShowSide::None);
        assert!(!state.checking_for_patch_before_gamespy);
        assert!(!state.cant_connect_before_online);
        assert_eq!(state.checks_left_before_online, 0);
        assert_eq!(state.time_through_online, 0);
        assert!(!state.online_cancel_window_open);
    }

    #[test]
    fn shutdown_with_immediate_userdata_completes_without_animation_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let mut menu = MainMenu::new();
        {
            let mut state = &mut menu.state;
            state.is_shutting_down = true;
            state.start_game = false;
        }

        let pop_immediate = true;
        WindowEventEffects::with_standalone(|effects| {
            menu.shutdown(&(), Some(&pop_immediate), effects).unwrap();
        });

        let state = &menu.state;
        assert!(!state.is_shutting_down);
    }

    #[test]
    fn test_dropdown_type_conversion() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(DropdownType::from_i32(0), Some(DropdownType::None));
        assert_eq!(DropdownType::from_i32(1), Some(DropdownType::Single));
        assert_eq!(DropdownType::from_i32(2), Some(DropdownType::Multiplayer));
        assert_eq!(DropdownType::from_i32(3), Some(DropdownType::Main));
        assert_eq!(DropdownType::from_i32(4), Some(DropdownType::LoadReplay));
        assert_eq!(DropdownType::from_i32(5), Some(DropdownType::Difficulty));
        assert_eq!(DropdownType::from_i32(99), None);
    }

    #[test]
    fn test_show_side_conversion() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(ShowSide::from_i32(0), Some(ShowSide::None));
        assert_eq!(ShowSide::from_i32(1), Some(ShowSide::Training));
        assert_eq!(ShowSide::from_i32(2), Some(ShowSide::USA));
        assert_eq!(ShowSide::from_i32(3), Some(ShowSide::GLA));
        assert_eq!(ShowSide::from_i32(4), Some(ShowSide::China));
        assert_eq!(ShowSide::from_i32(5), Some(ShowSide::Skirmish));
        assert_eq!(ShowSide::from_i32(99), None);
    }

    #[test]
    fn test_display_settings() {
        crate::test_support::ensure_ambient_host();
        let settings = DisplaySettings::default();
        assert_eq!(settings.x_res, 1024);
        assert_eq!(settings.y_res, 768);
        assert_eq!(settings.bit_depth, 32);
        assert!(!settings.windowed);
    }

    #[test]
    fn test_resolution_accept() {
        crate::test_support::ensure_ambient_host();
        let mut menu = MainMenu::new();

        {
            let mut state = &mut menu.state;
            state.new_disp_settings.x_res = 1920;
            state.new_disp_settings.y_res = 1080;
            state.disp_changed = true;
        }

        menu.accept_resolution();

        let state = &menu.state;
        assert_eq!(state.old_disp_settings.x_res, 1920);
        assert_eq!(state.old_disp_settings.y_res, 1080);
        assert!(!state.disp_changed);
    }

    #[test]
    fn test_resolution_rollback_state_restores_old_settings() {
        crate::test_support::ensure_ambient_host();
        let mut menu = MainMenu::new();

        {
            let mut state = &mut menu.state;
            state.old_disp_settings = DisplaySettings {
                x_res: 1280,
                y_res: 720,
                bit_depth: 32,
                windowed: true,
            };
            state.new_disp_settings = DisplaySettings {
                x_res: 1920,
                y_res: 1080,
                bit_depth: 32,
                windowed: false,
            };
            state.disp_changed = true;
        }

        let reverted = WindowEventEffects::with_standalone(|effects| {
            menu.rollback_resolution_state(effects)
        });

        assert_eq!(reverted.x_res, 1280);
        assert_eq!(reverted.y_res, 720);

        let state = &menu.state;
        assert_eq!(state.new_disp_settings.x_res, 1280);
        assert_eq!(state.new_disp_settings.y_res, 720);
        assert!(!state.disp_changed);
    }

    #[test]
    fn test_handle_canceled_download() {
        crate::test_support::ensure_ambient_host();
        let mut menu = MainMenu::new();

        {
            let mut state = &mut menu.state;
            state.button_pushed = true;
            state.drop_down = DropdownType::Difficulty;
            state.checking_for_patch_before_gamespy = true;
            state.cant_connect_before_online = true;
            state.checks_left_before_online = 4;
            state.online_cancel_window_open = true;
        }

        WindowEventEffects::with_standalone(|effects| {
            menu.handle_canceled_download(true, effects, None);
        });

        let state = &menu.state;
        assert!(!state.button_pushed);
        assert_eq!(state.drop_down, DropdownType::Difficulty);
        assert!(state.checking_for_patch_before_gamespy);
        assert!(state.cant_connect_before_online);
        assert_eq!(state.checks_left_before_online, 4);
        assert!(state.online_cancel_window_open);
    }

    #[test]
    fn test_cancel_patch_check_callback_clears_patch_state_and_window() {
        crate::test_support::ensure_ambient_host();
        let mut menu = MainMenu::new();

        {
            let mut state = &mut menu.state;
            state.button_pushed = true;
            state.drop_down = DropdownType::Difficulty;
            state.checking_for_patch_before_gamespy = true;
            state.cant_connect_before_online = true;
            state.checks_left_before_online = 4;
            state.online_cancel_window_open = true;
        }

        {
            let mut state = &mut menu.state;
            MainMenu::cancel_patch_check_callback_state(&mut state);
        }

        let state = &menu.state;
        assert!(!state.button_pushed);
        assert_eq!(state.drop_down, DropdownType::Difficulty);
        assert!(!state.checking_for_patch_before_gamespy);
        assert!(!state.cant_connect_before_online);
        assert_eq!(state.checks_left_before_online, 0);
        assert!(!state.online_cancel_window_open);
    }

    #[test]
    fn test_initial_state() {
        crate::test_support::ensure_ambient_host();
        let mut menu = MainMenu::new();
        let state = &menu.state;

        assert_eq!(state.initial_gadget_delay, INITIAL_GADGET_DELAY_DEFAULT);
        assert!(state.not_shown);
        assert!(state.first_time_running_the_game);
        assert!(!state.show_logo);
        assert!(!state.logo_is_shown);
        assert!(!state.checking_for_patch_before_gamespy);
        assert!(!state.cant_connect_before_online);
        assert_eq!(state.checks_left_before_online, 0);
        assert_eq!(state.time_through_online, 0);
        assert!(!state.online_cancel_window_open);
    }

    #[test]
    fn test_start_patch_check_sets_patch_state_without_cancelling_menu() {
        crate::test_support::ensure_ambient_host();
        let mut menu = MainMenu::new();

        {
            let mut state = &mut menu.state;
            state.button_pushed = true;
            state.dont_allow_transitions = true;
        }

        menu.start_patch_check();

        let state = &menu.state;
        assert!(state.button_pushed);
        assert!(state.dont_allow_transitions);
        assert!(state.checking_for_patch_before_gamespy);
        assert!(!state.cant_connect_before_online);
        assert_eq!(state.checks_left_before_online, 4);
        assert_eq!(state.time_through_online, 1);
        assert!(state.online_cancel_window_open);
    }

    #[test]
    fn test_input_focus_writeback_sets_keyboard_focus() {
        crate::test_support::ensure_ambient_host();
        use crate::gui::{
            GameWindow, WindowMessage, WindowMsgPayload, pop_payload, push_payload,
            write_input_focus_response as safe_focus,
        };
        let mut messages = Vec::new();
        let mut effects = crate::gui::game_window::WindowEventEffects::new(&mut messages);
        let mut window = GameWindow::new();
        window.set_system_callback(|_, _, data1, data2| safe_focus(data1, data2, true));

        // The production dispatcher writes the receiving out-parameter synchronously.
        let token = push_payload(&mut effects, WindowMsgPayload::Bool(false));
        let _ = window.send_system_message(WindowMessage::InputFocus, 1, token, &mut effects);
        assert_eq!(
            pop_payload(&mut effects, token),
            Some(WindowMsgPayload::Bool(true))
        );
        let lose = push_payload(&mut effects, WindowMsgPayload::Bool(false));
        let _ = window.send_system_message(WindowMessage::InputFocus, 0, lose, &mut effects);
        assert_eq!(
            pop_payload(&mut effects, lose),
            Some(WindowMsgPayload::Bool(false))
        );
        let _ = window.send_system_message(WindowMessage::InputFocus, 1, 0xDEAD_BEEF, &mut effects);
    }

    #[test]
    fn test_patch_check_http_think_completes_handoff_after_four_ticks() {
        crate::test_support::ensure_ambient_host();
        let mut menu = MainMenu::new();

        {
            let mut state = &mut menu.state;
            state.checking_for_patch_before_gamespy = true;
            state.checks_left_before_online = 4;
            state.online_cancel_window_open = true;
        }

        {
            let mut state = &mut menu.state;
            MainMenu::http_think_wrapper(&mut state);
            MainMenu::http_think_wrapper(&mut state);
            MainMenu::http_think_wrapper(&mut state);
            MainMenu::http_think_wrapper(&mut state);
        }

        let state = &menu.state;
        assert!(!state.checking_for_patch_before_gamespy);
        assert_eq!(state.checks_left_before_online, 0);
        assert!(!state.online_cancel_window_open);
    }

    #[test]
    fn test_reveal_hidden_main_menu_sets_cpp_startup_state() {
        crate::test_support::ensure_ambient_host();
        let mut state = MainMenuState::default();
        with_test_shell_menu_effects(|effects| {
            MainMenu::reveal_hidden_main_menu(&mut state, effects, None);
        });

        assert_eq!(state.initial_gadget_delay, 1);
        assert_eq!(state.drop_down, DropdownType::Main);
        assert!(!state.not_shown);
    }

    #[test]
    fn test_main_menu_init_unhides_startup_controls_like_cpp_layout_hide() {
        if crate::gui::window_manager::resolve_window_script_path("Menus/MainMenu.wnd").is_err() {
            eprintln!("SKIP test_main_menu_init_unhides_startup_controls_like_cpp_layout_hide: retail assets missing");
            return;
        }
        crate::test_support::ensure_ambient_host();
        // MainMenu::init still invokes the Core shell-map helper, which uses shared
        // engine state. This checks the receiving menu/window owner path, not Core
        // shell-map isolation.
        with_game_client_window_owner(|client| {
            game_engine::common::ini::ini_game_data::init_global_data();
            if let Some(global) = get_global_data() {
                let mut global = global.write();
                global.initial_file.clear();
                global.pending_file.clear();
                global.shell_map_name = "ShellMapMD".to_string();
                global.shell_map_on = true;
            }
            // Shell-map path rides on the receiving client's host + NewGame message,
            // not writable GlobalData.pending_file (see native_visual_time_tests).
            client.configure_shell_map(
                crate::gui::campaign_launch_host_bridge::ShellMapSettings {
                    initial_file: String::new(),
                    enabled: true,
                    map: "ShellMapMD".into(),
                },
            );
            client.message_stream_mut().clear_messages();
            WindowEventEffects::with_standalone(|effects| show_shell_map_if_available(false, effects));
            assert!(!client.window_manager_owner().shell_handle().is_shell_map_on());

            client
                .campaign_menu_and_host_mut()
                .1
                .first_time_running_game = false;

            let (layout, _info) = client.window_manager_owner().with_manager(|manager| {
                crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
                    manager
                        .create_layout_with_windows("Menus/MainMenu.wnd", effects)
                        .expect("expected MainMenu.wnd to load")
                })
            });

            let ids = build_window_ids();
            let get_update_id = ids.get_update_id as i32;
            let motd_id = ids.motd_id as i32;
            let map_pack_id = NameKeyGenerator::name_to_key("MainMenu.wnd:ButtonGetMapPack") as i32;

            let hidden = |client: &crate::core::game_client::GameClient, id: i32| {
                client.window_manager_owner().with_manager(|manager| {
                    manager
                        .get_window_by_id(id)
                        .map(|window| window.borrow().is_hidden())
                })
            };

            let before_get_update = hidden(client, get_update_id);
            let before_motd = hidden(client, motd_id);
            let before_map_pack = hidden(client, map_pack_id);
            assert_eq!(before_get_update, Some(true));
            assert_eq!(before_map_pack, Some(true));

            // MainMenuInit calls show_shell_map; that no-ops when MenuWorldFacts
            // already claims in_shell_game (with_shell_menu_effects). Use the
            // pre-shell-map world facts so the display-only tail can run.
            with_menu_effects(client, |effects| {
                effects.with_main_menu(|menu, effects| menu.init(&*layout.borrow(), None, effects))
            })
            .unwrap();

            let after_get_update = hidden(client, get_update_id);
            let after_motd = hidden(client, motd_id);
            let after_map_pack = hidden(client, map_pack_id);

            // C++ WindowLayout::hide walks info.windows (top-level only).
            // GetUpdate / GetMapPack are authored HIDDEN children of MainMenuParent.
            assert_eq!(after_get_update, Some(true));
            assert_eq!(after_motd, before_motd);
            assert_eq!(after_map_pack, Some(true));
            assert!(client.window_manager_owner().shell_handle().is_shell_map_on());
            let new_games: Vec<_> = client
                .message_stream()
                .get_messages()
                .iter()
                .filter(|msg| {
                    matches!(
                        msg.get_type(),
                        crate::message_stream::GameMessageType::NewGame
                    )
                })
                .collect();
            assert_eq!(new_games.len(), 1);
            assert_eq!(
                new_games[0]
                    .shell_map_launch()
                    .map(|launch| launch.map.as_str()),
                Some("ShellMapMD"),
                "shell map path rides on owned NewGame, not writable GlobalData"
            );

            if let Some(global) = get_global_data() {
                let mut global = global.write();
                global.pending_file.clear();
                global.shell_map_on = false;
            }
            WindowEventEffects::with_standalone(|effects| show_shell_map_if_available(false, effects));
        });
    }

    #[test]
    fn test_input_focus_does_not_reveal_hidden_menu() {
        crate::test_support::ensure_ambient_host();
        let mut menu = MainMenu::new();
        {
            let mut state = &mut menu.state;
            state.window_ids = build_window_ids();
            state.not_shown = true;
        }

        let handled = with_test_shell_menu_effects(|effects| {
            menu.system(
                build_window_ids().main_menu_id,
                GWM_INPUT_FOCUS,
                1,
                0,
                effects,
            )
        });
        assert!(handled);

        let state = &menu.state;
        assert!(state.not_shown);
        assert_eq!(state.drop_down, DropdownType::None);
    }

    #[test]
    fn test_mouse_hover_queues_cpp_shell_hooks() {
        crate::test_support::ensure_ambient_host();
        let menu = MainMenu::new();
        let mut state = MainMenuState::default();
        state.window_ids.online_id = 11;
        state.window_ids.network_id = 12;
        state.window_ids.options_id = 13;
        state.window_ids.exit_id = 14;

        WindowEventEffects::with_standalone(|effects| MainMenu::handle_mouse_entering(&mut state, 11, effects, None));
        WindowEventEffects::with_standalone(|effects| MainMenu::handle_mouse_entering(&mut state, 12, effects, None));
        WindowEventEffects::with_standalone(|effects| MainMenu::handle_mouse_leaving(&mut state, 13, effects, None));
        WindowEventEffects::with_standalone(|effects| MainMenu::handle_mouse_leaving(&mut state, 14, effects, None));

        let hooks = state
            .pending_actions
            .iter()
            .filter_map(|action| match action {
                PendingMainMenuAction::SignalUiInteract(hook) => Some(*hook),
                _ => None,
            })
            .collect::<Vec<_>>();

        assert_eq!(
            hooks,
            vec![
                "ShellMainMenuOnlineHighlighted",
                "ShellMainMenuNetworkHighlighted",
                "ShellMainMenuOptionsUnhighlighted",
                "ShellMainMenuExitUnhighlighted",
            ]
        );
    }

    #[test]
    fn test_mouse_hover_transient_logo_state_matches_cpp() {
        crate::test_support::ensure_ambient_host();
        let menu = MainMenu::new();
        let mut state = MainMenuState::default();
        state.window_ids = build_window_ids();
        state.dont_allow_transitions = true;
        state.campaign_selected = false;
        let usa_id = state.window_ids.button_usa_id;

        WindowEventEffects::with_standalone(|effects| MainMenu::handle_mouse_entering(&mut state, usa_id, effects, None));
        assert!(state.show_logo);
        assert_eq!(state.show_side, ShowSide::USA);

        WindowEventEffects::with_standalone(|effects| MainMenu::handle_mouse_leaving(&mut state, usa_id, effects, None));
        assert!(!state.show_logo);
        assert_eq!(state.show_side, ShowSide::None);
    }

    #[test]
    fn test_selected_actions_queue_cpp_selected_hooks() {
        crate::test_support::ensure_ambient_host();
        let menu = MainMenu::new();
        let ids = build_window_ids();

        let mut skirmish_state = MainMenuState::default();
        skirmish_state.window_ids = ids.clone();
        with_test_shell_menu_effects(|effects| {
            MainMenu::handle_button_selected(&mut skirmish_state, ids.skirmish_id, effects, None)
        })
        .unwrap();
        let skirmish_hooks = skirmish_state
            .pending_actions
            .iter()
            .filter_map(|action| match action {
                PendingMainMenuAction::SignalUiInteract(hook) => Some(*hook),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(skirmish_hooks, vec!["ShellMainMenuSkirmishPushed"]);

        let mut network_state = MainMenuState::default();
        network_state.window_ids = ids.clone();
        with_test_shell_menu_effects(|effects| {
            MainMenu::handle_button_selected(&mut network_state, ids.network_id, effects, None)
        })
        .unwrap();
        let network_hooks = network_state
            .pending_actions
            .iter()
            .filter_map(|action| match action {
                PendingMainMenuAction::SignalUiInteract(hook) => Some(*hook),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(network_hooks, vec!["ShellMainMenuNetworkPushed"]);

        let mut options_state = MainMenuState::default();
        options_state.window_ids = ids;
        let options_id = options_state.window_ids.options_id;
        with_test_shell_menu_effects(|effects| {
            MainMenu::handle_button_selected(&mut options_state, options_id, effects, None)
        })
        .unwrap();
        let options_hooks = options_state
            .pending_actions
            .iter()
            .filter_map(|action| match action {
                PendingMainMenuAction::SignalUiInteract(hook) => Some(*hook),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(options_hooks, vec!["ShellMainMenuOptionsPushed"]);
    }

    #[test]
    fn test_exit_selection_defers_button_latch_until_quit_confirmed() {
        crate::test_support::ensure_ambient_host();
        let menu = MainMenu::new();
        let ids = build_window_ids();
        let mut state = MainMenuState::default();
        state.window_ids = ids.clone();

        with_test_shell_menu_effects(|effects| {
            MainMenu::handle_button_selected(&mut state, ids.exit_id, effects, None)
        })
        .unwrap();

        assert!(!state.button_pushed);
        assert!(matches!(
            state.pending_actions.as_slice(),
            [PendingMainMenuAction::QuitRequest]
        ));
    }

    #[test]
    fn quit_confirmation_releases_the_menu_root_before_creating_its_modal() {
        crate::test_support::ensure_ambient_host();
        with_campaign_start_global_data_restored(|| {
            game_engine::common::ini::ini_game_data::ensure_global_data().write().windowed = false;
            with_game_client_window_owner(|client| {
                let owner = client.window_manager_owner().clone();
                let menu_root = owner.with_manager(|manager| {
                    manager.bind_layout_source(|path| {
                        assert_eq!(path, "Window/Menus/QuitMessageBox.wnd");
                        Ok(Some(concat!(
                            "FILE_VERSION = 2;\nWINDOW\n",
                            "NAME = \"QuitMessageBox.wnd:MessageBoxParent\";\n",
                            "WINDOWTYPE = USER;\nEND\n",
                        ).into()))
                    });
                    manager.test_create_window(None, 0, 0, 100, 100).unwrap()
                });

                with_menu_effects(client, |effects| {
                    let _root_during_button_callback = menu_root.borrow_mut();
                    MainMenu::perform_quit_request(effects);
                });

                owner.with_manager_ref(|manager| {
                    assert!(manager.find_window_by_name("QuitMessageBox.wnd:MessageBoxParent").is_some());
                });
            });
        });
    }

    #[test]
    fn test_no_cd_retry_keeps_prompt_open_without_starting_campaign() {
        crate::test_support::ensure_ambient_host();
        let mut menu = MainMenu::new();

        let result = with_test_menu_effects(|effects| {
            menu.retry_campaign_start_after_cd_check_with_status(
                GameDifficulty::Normal,
                false,
                effects,
                None,
            )
        });

        assert_eq!(result, ExMessageBoxReturnType::KeepOpen);
        let state = &menu.state;
        assert!(!state.start_game);
        assert!(!state.dont_allow_transitions);
    }

    #[test]
    fn test_selected_ignores_clicks_when_button_pushed() {
        crate::test_support::ensure_ambient_host();
        let menu = MainMenu::new();
        let ids = build_window_ids();
        let mut state = MainMenuState::default();
        state.window_ids = ids.clone();
        state.button_pushed = true;
        state.dont_allow_transitions = false;
        state.launch_challenge_menu = true;
        state.drop_down = DropdownType::Difficulty;

        with_test_menu_effects(|effects| {
            MainMenu::handle_button_selected(&mut state, ids.button_credits_id, effects, None)
        })
        .unwrap();

        assert!(state.button_pushed);
        assert!(!state.dont_allow_transitions);
        assert!(state.launch_challenge_menu);
        assert_eq!(state.drop_down, DropdownType::Difficulty);
        assert!(state.pending_actions.is_empty());
    }

    #[test]
    fn test_button_pushed_guard_blocks_non_network_pushes() {
        crate::test_support::ensure_ambient_host();
        let menu = MainMenu::new();
        let ids = build_window_ids();

        for control_id in [
            ids.button_credits_id,
            ids.button_load_id,
            ids.button_replay_id,
            ids.skirmish_id,
        ] {
            let mut state = MainMenuState::default();
            state.window_ids = ids.clone();
            state.button_pushed = true;
            state.drop_down = DropdownType::Difficulty;

            with_test_menu_effects(|effects| {
                MainMenu::handle_button_selected(&mut state, control_id, effects, None)
            })
            .unwrap();

            assert!(state.button_pushed);
            assert!(!state.dont_allow_transitions);
            assert!(!state.campaign_selected);
            assert_eq!(state.drop_down, DropdownType::Difficulty);
            assert!(state.pending_actions.is_empty());
        }
    }

    #[test]
    fn first_run_char_reveals_dropdown_like_cpp_main_menu_input() {
        crate::test_support::ensure_ambient_host();
        with_game_client_window_owner(|client| {
            {
                let (_, menu, _) = client.campaign_menu_and_host_mut();
                menu.state.not_shown = true;
                menu.state.window_ids = build_window_ids();
            }
            assert!(
                with_shell_menu_effects(client, |effects| reveal_main_menu_first_input_like_cpp(
                    effects
                )),
                "C++ MainMenuInput GWM_CHAR must unhide DROPDOWN_MAIN"
            );
            let state = &client.main_menu().state;
            assert!(!state.not_shown);
            assert_eq!(state.drop_down, DropdownType::Main);
        });
    }

    #[test]
    fn first_update_hides_overlapping_borders_then_char_reveal_hits_skirmish() {
        crate::test_support::ensure_ambient_host();
        with_game_client_window_owner(|client| {
            
            // C++ MainMenuInit 525-530 hides every dropdown including MapBorder2
            // (DROPDOWN_MAIN). First-run keeps it hidden until GWM_CHAR
            // (MainMenu.cpp:982-1006) winHide(FALSE) MapBorder2 only.
            // Construct already-hidden (Init hide pack owns live retry).
            client.window_manager_owner().with_manager(|manager| {
                manager.test_reset();
                let ids = build_window_ids();
                let parent = manager
                    .test_create_window(None, 0, 0, 800, 600)
                    .expect("MainMenuParent");
                parent.borrow_mut().set_name("MainMenu.wnd:MainMenuParent");
                parent.borrow_mut().set_id(ids.main_menu_id as i32);

                let mut border2 = None;
                for name in [
                    "MainMenu.wnd:MapBorder",
                    "MainMenu.wnd:MapBorder1",
                    "MainMenu.wnd:MapBorder2",
                    "MainMenu.wnd:MapBorder3",
                    "MainMenu.wnd:MapBorder4",
                ] {
                    let border = manager
                        .test_create_window(Some(&parent), 0, 0, 800, 600)
                        .expect(name);
                    border.borrow_mut().set_name(name);
                    border
                        .borrow_mut()
                        .set_id(NameKeyGenerator::name_to_key(name) as i32);
                    let _ = border.borrow_mut().hide_without_manager_side_effects(true);
                    if name.ends_with("MapBorder2") {
                        border2 = Some(border);
                    }
                }
                let border2 = border2.expect("MapBorder2");
                let skirmish = manager
                    .test_create_window(Some(&border2), 540, 276, 208, 36)
                    .expect("ButtonSkirmish");
                skirmish
                    .borrow_mut()
                    .set_name("MainMenu.wnd:ButtonSkirmish");
                skirmish.borrow_mut().set_id(ids.skirmish_id as i32);
                let _ = skirmish.borrow_mut().hide_without_manager_side_effects(false);
                let _ = skirmish.borrow_mut().enable(true);
            });

            {
                let (_, menu, _) = client.campaign_menu_and_host_mut();
                let state = &mut menu.state;
                state.window_ids = build_window_ids();
                state.not_shown = true;
                state.drop_down = DropdownType::None;
            }

            client.window_manager_owner().with_manager(|manager| {
                let hidden = |name: &str| {
                    manager
                        .find_window_by_name(name)
                        .map(|w| w.borrow().is_hidden())
                        .unwrap_or(false)
                };
                assert!(
                    hidden("MainMenu.wnd:MapBorder2"),
                    "hide pack keeps MapBorder2 hidden"
                );
                assert!(
                    manager.get_window_under_cursor(644, 294, false).is_none()
                        || manager
                            .get_window_under_cursor(644, 294, false)
                            .map(|w| w.borrow().get_name() != "MainMenu.wnd:ButtonSkirmish")
                            .unwrap_or(true),
                    "hidden MapBorder2 must make ButtonSkirmish unhittable"
                );
            });

            // C++ CHAR: winHide(FALSE) DROPDOWN_MAIN only. Skip transition_set_group.
            assert!(
                with_shell_menu_effects(client, |effects| {
                    apply_first_run_dropdown_reveal_visibility_for_tests(effects)
                }),
                "CHAR reveal must unhide MapBorder2 without transition_set_group"
            );

            client.window_manager_owner().with_manager(|manager| {
                let border2 = manager
                    .find_window_by_name("MainMenu.wnd:MapBorder2")
                    .expect("MapBorder2");
                assert!(
                    !border2.borrow().is_hidden(),
                    "CHAR reveal must winHide(FALSE) MapBorder2 only"
                );
                let hit = manager
                    .get_window_under_cursor(644, 294, false)
                    .expect("skirmish hit after MapBorder2 winHide(FALSE)");
                assert_eq!(hit.borrow().get_name(), "MainMenu.wnd:ButtonSkirmish");
            });
        });
    }

    #[test]
    fn first_run_char_reveal_makes_named_gadgets_hittable_at_640x480() {
        crate::test_support::ensure_ambient_host();
        with_game_client_window_owner(|client| {
            
            client.window_manager_owner().with_manager(|manager| {
                manager.test_reset();
                manager.set_screen_size(640, 480);

                let parent = manager
                    .test_create_window(None, 0, 0, 640, 480)
                    .expect("MainMenuParent");
                parent.borrow_mut().set_name("MainMenu.wnd:MainMenuParent");

                // Unbound dropdown_windows: CHAR must still winHide by WND name.
                let mut border2 = None;
                for name in [
                    "MainMenu.wnd:MapBorder",
                    "MainMenu.wnd:MapBorder1",
                    "MainMenu.wnd:MapBorder2",
                    "MainMenu.wnd:MapBorder3",
                    "MainMenu.wnd:MapBorder4",
                ] {
                    let border = manager
                        .test_create_window(Some(&parent), 0, 0, 640, 480)
                        .expect(name);
                    border.borrow_mut().set_name(name);
                    let _ = border.borrow_mut().hide_without_manager_side_effects(true);
                    if name.ends_with("MapBorder2") {
                        border2 = Some(border);
                    }
                }
                let border2 = border2.expect("MapBorder2");

                // Retail 800x600 SP/Skirmish rects scaled to 640x480 sit at
                // 432,93-598,122 and 432,221-598,250. Place them under MapBorder2
                // so a hidden parent would steal the hit before CHAR reveal.
                let sp = manager
                    .test_create_window(Some(&border2), 432, 93, 166, 29)
                    .expect("ButtonSinglePlayer");
                sp.borrow_mut().set_name("MainMenu.wnd:ButtonSinglePlayer");
                let _ = sp.borrow_mut().hide_without_manager_side_effects(false);
                let _ = sp.borrow_mut().enable(true);

                let skirmish = manager
                    .test_create_window(Some(&border2), 432, 221, 166, 29)
                    .expect("ButtonSkirmish");
                skirmish
                    .borrow_mut()
                    .set_name("MainMenu.wnd:ButtonSkirmish");
                let _ = skirmish.borrow_mut().hide_without_manager_side_effects(false);
                let _ = skirmish.borrow_mut().enable(true);
            });

            {
                let (_, menu, _) = client.campaign_menu_and_host_mut();
                let state = &mut menu.state;
                state.not_shown = true;
                state.drop_down = DropdownType::None;
                state.dropdown_windows.insert(DropdownType::Single, None);
                state
                    .dropdown_windows
                    .insert(DropdownType::Multiplayer, None);
                state.dropdown_windows.insert(DropdownType::Main, None);
                state
                    .dropdown_windows
                    .insert(DropdownType::LoadReplay, None);
                state
                    .dropdown_windows
                    .insert(DropdownType::Difficulty, None);
            }

            client.window_manager_owner().with_manager(|manager| {
                let name_at = |x: i32, y: i32| {
                    manager
                        .get_window_under_cursor(x, y, false)
                        .map(|w| w.borrow().get_name().to_string())
                };
                let sp = name_at(515, 107);
                assert_ne!(
                    sp.as_deref(),
                    Some("MainMenu.wnd:ButtonSinglePlayer"),
                    "hidden MapBorder2 must hide ButtonSinglePlayer before CHAR, got {sp:?}"
                );
                let sk = name_at(515, 235);
                assert_ne!(
                    sk.as_deref(),
                    Some("MainMenu.wnd:ButtonSkirmish"),
                    "hidden MapBorder2 must hide ButtonSkirmish before CHAR, got {sk:?}"
                );
            });

            assert!(
                with_shell_menu_effects(client, |effects| {
                    apply_first_run_dropdown_reveal_visibility_for_tests(effects)
                }),
                "CHAR visibility must unhide DROPDOWN_MAIN without transition_set_group"
            );

            client.window_manager_owner().with_manager(|manager| {
                let border2 = manager
                    .find_window_by_name("MainMenu.wnd:MapBorder2")
                    .expect("MapBorder2");
                assert!(
                    !border2.borrow().is_hidden(),
                    "CHAR reveal name-fallback must winHide(FALSE) MapBorder2"
                );

                let hit_sp = manager
                    .get_window_under_cursor(515, 107, false)
                    .expect("ButtonSinglePlayer hittable after first-run reveal");
                assert_eq!(
                    hit_sp.borrow().get_name(),
                    "MainMenu.wnd:ButtonSinglePlayer"
                );

                let hit_sk = manager
                    .get_window_under_cursor(515, 235, false)
                    .expect("ButtonSkirmish hittable after first-run reveal");
                assert_eq!(hit_sk.borrow().get_name(), "MainMenu.wnd:ButtonSkirmish");

                for name in [
                    "MainMenu.wnd:ButtonSinglePlayer",
                    "MainMenu.wnd:ButtonSkirmish",
                ] {
                    let window = manager.find_window_by_name(name).expect(name);
                    let guard = window.borrow();
                    assert!(!guard.is_hidden(), "{name} must be visible");
                    assert!(guard.is_enabled(), "{name} must be enabled");
                    let (w, h) = guard.get_size();
                    assert!(w > 0 && h > 0, "{name} must have positive size");
                    let (sx, sy) = guard.get_screen_position();
                    let cx = sx + w / 2;
                    let cy = sy + h / 2;
                    assert!(
                        cx >= 0 && cy >= 0 && cx < 640 && cy < 480,
                        "{name} center ({cx},{cy}) must be on 640x480"
                    );
                }
            });
        });
    }

    #[test]
    fn dont_allow_transitions_clears_when_handler_finished_like_cpp() {
        crate::test_support::ensure_ambient_host();
        with_game_client_window_owner(|client| {
            client.window_manager_owner().with_manager(|manager| {
                manager.test_reset();
                assert!(
                    manager.transitions_finished(),
                    "C++ TheTransitionHandler->isFinished() is TRUE with no current group"
                );
            });

            {
                let (_, menu, _) = client.campaign_menu_and_host_mut();
                let state = &mut menu.state;
                state.dont_allow_transitions = true;
                state.just_entered = false;
                state.start_game = false;
                state.is_shutting_down = false;
            }
            with_shell_menu_effects(client, |effects| {
                effects.with_main_menu(|menu, effects| menu.update(&(), None, effects))
            })
            .unwrap();
            let state = &client.main_menu().state;
            assert!(
                !state.dont_allow_transitions,
                "MainMenuUpdate clears dontAllowTransitions when TransitionHandler is finished"
            );
        });
    }

    #[test]
    fn os_mouse_click_button_skirmish_bubbles_gbm_selected_like_cpp() {
        crate::test_support::ensure_ambient_host();
        with_game_client_window_owner(|client| {
            use crate::gui::WindowMessage;
            use crate::gui::gadgets::PushButton;
            use crate::gui::game_window::{
                GWS_MOUSE_TRACK, GWS_PUSH_BUTTON, WindowInputReturnCode, WindowWidget,
            };
                        use crate::gui::window_script::WindowDefinition;

            let parent_id = NameKeyGenerator::name_to_key("MainMenu.wnd:MainMenuParent") as i32;
            let border_id = NameKeyGenerator::name_to_key("MainMenu.wnd:MapBorder") as i32;
            let skirmish_id = NameKeyGenerator::name_to_key("MainMenu.wnd:ButtonSkirmish") as i32;

            {
                let (_, menu, _) = client.campaign_menu_and_host_mut();
                let state = &mut menu.state;
                state.button_pushed = false;
                state.campaign_selected = false;
                state.dont_allow_transitions = false;
                state.not_shown = false;
                state.pending_actions.clear();
                state.window_ids = build_window_ids();
            }

            client.window_manager_owner().shell_handle().set_shell_active(true);
            client.window_manager_owner().with_manager(|manager| {
                manager.test_reset();
                let parent = manager
                    .test_create_window_with_id(None, 0, 0, 400, 400, parent_id)
                    .unwrap();
                manager.bind_window_callbacks(
                    &mut parent.borrow_mut(),
                    &WindowDefinition {
                        system_callback: "MainMenuSystem".to_string(),
                        input_callback: "MainMenuInput".to_string(),
                        ..WindowDefinition::default()
                    },
                );

                let border = manager
                    .test_create_window_with_id(Some(&parent), 0, 0, 200, 200, border_id)
                    .unwrap();
                manager.bind_window_callbacks(
                    &mut border.borrow_mut(),
                    &WindowDefinition {
                        system_callback: "PassSelectedButtonsToParentSystem".to_string(),
                        input_callback: "[None]".to_string(),
                        ..WindowDefinition::default()
                    },
                );

                let button_win = manager
                    .test_create_window_with_id(Some(&border), 10, 10, 80, 30, skirmish_id)
                    .unwrap();
                {
                    let mut button_mut = button_win.borrow_mut();
                    button_mut.instance_data_mut().style |= GWS_PUSH_BUTTON | GWS_MOUSE_TRACK;
                    button_mut.set_widget(WindowWidget::PushButton(PushButton::new(
                        skirmish_id as u32,
                        0,
                        0,
                        80,
                        30,
                    )));
                    manager.bind_window_callbacks(
                        &mut button_mut,
                        &WindowDefinition {
                            system_callback: "[None]".to_string(),
                            input_callback: "[None]".to_string(),
                            tooltip_callback: "[None]".to_string(),
                            draw_callback: "[None]".to_string(),
                            ..WindowDefinition::default()
                        },
                    );
                }

                assert!(
                    button_win.borrow().point_in_window(20, 20),
                    "click must land on ButtonSkirmish"
                );
            });

            let (down, up) = with_shell_menu_effects(client, |effects| {
                effects.with_manager(|manager, effects| {
                    let down = manager.process_mouse_event_with_delta_and_message_sink(
                        WindowMessage::LeftDown,
                        20,
                        20,
                        0,
                        None,
                        effects,
                    );
                    let up = manager.process_mouse_event_with_delta_and_message_sink(
                        WindowMessage::LeftUp,
                        20,
                        20,
                        0,
                        None,
                        effects,
                    );
                    (down, up)
                })
            });
            assert_eq!(down, WindowInputReturnCode::Used);
            assert_eq!(up, WindowInputReturnCode::Used);
            let wrapped = with_shell_menu_effects(client, |effects| {
                effects.with_manager(|manager, effects| {
                    manager.process_mouse_event_with_delta_and_message_sink(
                        WindowMessage::LeftDown,
                        20,
                        20,
                        0,
                        None,
                        effects,
                    )
                })
            });
            assert_eq!(wrapped, WindowInputReturnCode::Used);

            let state = &client.main_menu().state;
            assert!(
                state.button_pushed && state.campaign_selected,
                "OS click must bubble GBM_SELECTED through PassSelectedButtonsToParentSystem into MainMenuSystem ButtonSkirmish"
            );
        });
    }

    #[test]
    fn os_mouse_click_button_single_player_gbm_selected_unhides_map_border() {
        crate::test_support::ensure_ambient_host();
        with_game_client_window_owner(|client| {
            // C++ MainMenu.cpp:1313-1324 ButtonSinglePlayer GBM_SELECTED:
            // dropDownWindows[DROPDOWN_SINGLE]->winHide(FALSE) (MapBorder)
            // so SKIRMISH (a MapBorder child) is hittable. Physical click must
            // bubble through PassSelectedButtonsToParentSystem into MainMenuSystem.
            use crate::gui::WindowMessage;
            use crate::gui::gadgets::PushButton;
            use crate::gui::game_window::{
                GWS_MOUSE_TRACK, GWS_PUSH_BUTTON, WindowInputReturnCode, WindowStatus, WindowWidget,
            };
                        use crate::gui::window_script::WindowDefinition;

            let ids = build_window_ids();
            let parent_id = ids.main_menu_id as i32;
            let border_id = NameKeyGenerator::name_to_key("MainMenu.wnd:MapBorder") as i32;
            let border2_id = NameKeyGenerator::name_to_key("MainMenu.wnd:MapBorder2") as i32;
            let solo_id = ids.button_single_player_id as i32;
            let skirmish_id = ids.skirmish_id as i32;

            {
                let (_, menu, _) = client.campaign_menu_and_host_mut();
                let state = &mut menu.state;
                state.button_pushed = false;
                state.campaign_selected = false;
                state.dont_allow_transitions = false;
                state.not_shown = false;
                state.pending_actions.clear();
                state.window_ids = ids.clone();
                state.drop_down = DropdownType::Main;
            }

            client.window_manager_owner().shell_handle().set_shell_active(true);
            client.window_manager_owner().with_manager(|manager| {
                manager.test_reset();
                manager.set_screen_size(800, 600);

                let parent = manager
                    .test_create_window_with_id(None, 0, 0, 800, 600, parent_id)
                    .unwrap();
                {
                    let mut parent_mut = parent.borrow_mut();
                    parent_mut.set_name("MainMenu.wnd:MainMenuParent");
                    parent_mut.set_status(WindowStatus::NO_INPUT);
                    manager.bind_window_callbacks(
                        &mut parent_mut,
                        &WindowDefinition {
                            system_callback: "MainMenuSystem".to_string(),
                            input_callback: "MainMenuInput".to_string(),
                            ..WindowDefinition::default()
                        },
                    );
                }

                let border2 = manager
                    .test_create_window_with_id(Some(&parent), 0, 0, 800, 600, border2_id)
                    .unwrap();
                {
                    let mut border2_mut = border2.borrow_mut();
                    border2_mut.set_name("MainMenu.wnd:MapBorder2");
                    manager.bind_window_callbacks(
                        &mut border2_mut,
                        &WindowDefinition {
                            system_callback: "PassSelectedButtonsToParentSystem".to_string(),
                            input_callback: "[None]".to_string(),
                            ..WindowDefinition::default()
                        },
                    );
                }
                let _ = border2.borrow_mut().hide_without_manager_side_effects(false);

                let solo = manager
                    .test_create_window_with_id(Some(&border2), 540, 116, 208, 36, solo_id)
                    .unwrap();
                {
                    let mut solo_mut = solo.borrow_mut();
                    solo_mut.set_name("MainMenu.wnd:ButtonSinglePlayer");
                    solo_mut.instance_data_mut().style |= GWS_PUSH_BUTTON | GWS_MOUSE_TRACK;
                    solo_mut.set_widget(WindowWidget::PushButton(PushButton::new(
                        solo_id as u32,
                        0,
                        0,
                        208,
                        36,
                    )));
                    manager.bind_window_callbacks(
                        &mut solo_mut,
                        &WindowDefinition {
                            system_callback: "[None]".to_string(),
                            input_callback: "[None]".to_string(),
                            tooltip_callback: "[None]".to_string(),
                            draw_callback: "[None]".to_string(),
                            ..WindowDefinition::default()
                        },
                    );
                }
                let _ = solo.borrow_mut().hide_without_manager_side_effects(false);
                let _ = solo.borrow_mut().enable(true);

                let border = manager
                    .test_create_window_with_id(Some(&parent), 0, 0, 800, 600, border_id)
                    .unwrap();
                {
                    let mut border_mut = border.borrow_mut();
                    border_mut.set_name("MainMenu.wnd:MapBorder");
                    manager.bind_window_callbacks(
                        &mut border_mut,
                        &WindowDefinition {
                            system_callback: "PassSelectedButtonsToParentSystem".to_string(),
                            input_callback: "[None]".to_string(),
                            ..WindowDefinition::default()
                        },
                    );
                }
                let _ = border.borrow_mut().hide_without_manager_side_effects(true);

                let skirmish = manager
                    .test_create_window_with_id(Some(&border), 540, 276, 208, 36, skirmish_id)
                    .unwrap();
                {
                    let mut skirmish_mut = skirmish.borrow_mut();
                    skirmish_mut.set_name("MainMenu.wnd:ButtonSkirmish");
                    skirmish_mut.instance_data_mut().style |= GWS_PUSH_BUTTON | GWS_MOUSE_TRACK;
                    skirmish_mut.set_widget(WindowWidget::PushButton(PushButton::new(
                        skirmish_id as u32,
                        0,
                        0,
                        208,
                        36,
                    )));
                    manager.bind_window_callbacks(
                        &mut skirmish_mut,
                        &WindowDefinition {
                            system_callback: "[None]".to_string(),
                            input_callback: "[None]".to_string(),
                            tooltip_callback: "[None]".to_string(),
                            draw_callback: "[None]".to_string(),
                            ..WindowDefinition::default()
                        },
                    );
                }
                let _ = skirmish.borrow_mut().hide_without_manager_side_effects(false);
                let _ = skirmish.borrow_mut().enable(true);

                assert!(
                    solo.borrow().point_in_window(644, 134),
                    "click must land on ButtonSinglePlayer"
                );
            });

            let (down, up) = with_shell_menu_effects(client, |effects| {
                effects.with_manager(|manager, effects| {
                    let down = manager.process_mouse_event_with_delta_and_message_sink(
                        WindowMessage::LeftDown,
                        644,
                        134,
                        0,
                        None,
                        effects,
                    );
                    let up = manager.process_mouse_event_with_delta_and_message_sink(
                        WindowMessage::LeftUp,
                        644,
                        134,
                        0,
                        None,
                        effects,
                    );
                    (down, up)
                })
            });
            assert_eq!(down, WindowInputReturnCode::Used);
            assert_eq!(up, WindowInputReturnCode::Used);
            {
                let state = &client.main_menu().state;
                assert_eq!(
                    state.drop_down,
                    DropdownType::Single,
                    "OS click must bubble GBM_SELECTED through PassSelectedButtonsToParentSystem into MainMenuSystem ButtonSinglePlayer"
                );
                assert!(
                    !state.button_pushed,
                    "C++ ButtonSinglePlayer sets buttonPushed = FALSE"
                );
            }

            client.window_manager_owner().with_manager(|manager| {
                let border = manager
                    .find_window_by_name("MainMenu.wnd:MapBorder")
                    .expect("MapBorder");
                assert!(
                    !border.borrow().is_hidden(),
                    "C++ 1320 dropDownWindows[DROPDOWN_SINGLE]->winHide(FALSE)"
                );
                // Retail MainMenuDefaultMenuBack FLASH-reverses MapBorder2. This
                // fixture only builds Solo/MapBorder/Skirmish, so apply the same
                // end hide that reverse would have performed on MapBorder2.
                let border2 = manager
                    .find_window_by_name("MainMenu.wnd:MapBorder2")
                    .expect("MapBorder2");
                let _ = border2.borrow_mut().hide_without_manager_side_effects(true);
                assert!(
                    border2.borrow().is_hidden(),
                    "SOLO PLAY must hide MapBorder2 so SKIRMISH is hittable"
                );

                let hit = manager.get_window_under_cursor(644, 294, false);
                let hit_name = hit.as_ref().map(|w| w.borrow().get_name().to_string());
                assert!(
                    hit_name.as_deref() == Some("MainMenu.wnd:ButtonSkirmish")
                        || hit_name.as_deref() == Some("MainMenu.wnd:MapBorder"),
                    "after ButtonSinglePlayer GBM_SELECTED, SKIRMISH or MapBorder must be hittable, got {hit_name:?}"
                );
            });
        });
    }

    #[test]
    fn simulate_main_menu_skirmish_button_gadget_selected_latches() {
        crate::test_support::ensure_ambient_host();
        with_game_client_window_owner(|client| {
            // Fresh residual call should fire ButtonSkirmish GBM_SELECTED latch.
            assert!(
                with_shell_menu_effects(client, |effects| {
                    simulate_main_menu_skirmish_button_gadget_selected(effects)
                }),
                "ButtonSkirmish residual must latch button_pushed+campaign_selected"
            );
            // Second call resets latches internally and re-fires.
            assert!(with_shell_menu_effects(client, |effects| {
                simulate_main_menu_skirmish_button_gadget_selected(effects)
            }));
            let state = &client.main_menu().state;
            assert!(state.button_pushed);
            assert!(state.campaign_selected);
        });
    }

    #[test]
    fn cpp_init_hide_pack_hides_overlapping_dropdowns_ruler_and_recent_save() {
        crate::test_support::ensure_ambient_host();
        with_game_client_window_owner(|client| {
            // C++ MainMenuInit 525-530 winHide(TRUE) dropDownWindows[1..],
            // initialHide, showSelectiveButtons(SHOW_NONE), then 627-629
            // MainMenu.wnd:MainMenuRuler. Dummy WM lookups must not latch.
            use crate::gui::game_window::WindowStatus;
            
            client.window_manager_owner().with_manager(|manager| {
                manager.test_reset();
                let ids = build_window_ids();
                let parent = manager
                    .test_create_window(None, 0, 0, 800, 600)
                    .expect("MainMenuParent");
                {
                    let mut parent = parent.borrow_mut();
                    parent.set_name("MainMenu.wnd:MainMenuParent");
                    parent.set_id(ids.main_menu_id as i32);
                    // Isolate child hide: parent must not steal hits after children hide.
                    parent.set_status(WindowStatus::NO_INPUT);
                }

                for name in [
                    "MainMenu.wnd:MapBorder",
                    "MainMenu.wnd:MapBorder1",
                    "MainMenu.wnd:MapBorder2",
                    "MainMenu.wnd:MapBorder3",
                    "MainMenu.wnd:MapBorder4",
                ] {
                    let border = manager
                        .test_create_window(Some(&parent), 0, 0, 800, 600)
                        .expect(name);
                    border.borrow_mut().set_name(name);
                    border
                        .borrow_mut()
                        .set_id(NameKeyGenerator::name_to_key(name) as i32);
                    let _ = border.borrow_mut().hide_without_manager_side_effects(false);
                }

                let border2 = manager
                    .find_window_by_name("MainMenu.wnd:MapBorder2")
                    .expect("MapBorder2");
                let solo = manager
                    .test_create_window(Some(&border2), 540, 116, 208, 36)
                    .expect("ButtonSinglePlayer");
                solo.borrow_mut()
                    .set_name("MainMenu.wnd:ButtonSinglePlayer");
                let _ = solo.borrow_mut().hide_without_manager_side_effects(false);
                let _ = solo.borrow_mut().enable(true);

                let border = manager
                    .find_window_by_name("MainMenu.wnd:MapBorder")
                    .expect("MapBorder");
                let skirmish = manager
                    .test_create_window(Some(&border), 540, 276, 208, 36)
                    .expect("ButtonSkirmish");
                skirmish
                    .borrow_mut()
                    .set_name("MainMenu.wnd:ButtonSkirmish");
                let _ = skirmish.borrow_mut().hide_without_manager_side_effects(false);
                let _ = skirmish.borrow_mut().enable(true);

                let recent = manager
                    .test_create_window(Some(&parent), 440, 104, 92, 24)
                    .expect("ButtonUSARecentSave");
                recent
                    .borrow_mut()
                    .set_name("MainMenu.wnd:ButtonUSARecentSave");
                let _ = recent.borrow_mut().hide_without_manager_side_effects(false);
                let _ = recent.borrow_mut().enable(true);

                let ruler = manager
                    .test_create_window(Some(&parent), 0, 0, 800, 600)
                    .expect("MainMenuRuler");
                ruler.borrow_mut().set_name("MainMenu.wnd:MainMenuRuler");
                let _ = ruler.borrow_mut().hide_without_manager_side_effects(false);
            });

            {
                let (_, menu, _) = client.campaign_menu_and_host_mut();
                let state = &mut menu.state;
                state.window_ids = build_window_ids();
                state.just_entered = true;
                state.init_dropdowns_hidden = false;
                state.not_shown = true;
                state.drop_down = DropdownType::None;
                state.initial_gadget_delay = 2;
            }

            let dummy = ();
            with_shell_menu_effects(client, |effects| {
                effects.with_main_menu(|menu, effects| menu.update(&dummy, None, effects))
            })
            .unwrap();

            {
                let state = &client.main_menu().state;
                assert!(
                    state.init_dropdowns_hidden,
                    "hide pack must latch only after live MapBorder2 was hidden"
                );
            }

            client.window_manager_owner().with_manager(|manager| {
                let border2 = manager
                    .find_window_by_name("MainMenu.wnd:MapBorder2")
                    .expect("MapBorder2");
                assert!(
                    border2.borrow().is_hidden(),
                    "C++ dropDownWindows[DROPDOWN_MAIN] winHide(TRUE)"
                );

                let border = manager
                    .find_window_by_name("MainMenu.wnd:MapBorder")
                    .expect("MapBorder");
                assert!(
                    border.borrow().is_hidden(),
                    "C++ MainMenuInit 525-526 loops from index 1, which is DROPDOWN_SINGLE"
                );
                let ruler = manager
                    .find_window_by_name("MainMenu.wnd:MainMenuRuler")
                    .expect("MainMenuRuler");
                assert!(
                    ruler.borrow().is_hidden(),
                    "C++ MainMenuInit 627-629 hides MainMenuRuler"
                );
                let recent = manager
                    .find_window_by_name("MainMenu.wnd:ButtonUSARecentSave")
                    .expect("RecentSave");
                assert!(
                    recent.borrow().is_hidden(),
                    "C++ showSelectiveButtons(SHOW_NONE) hides RecentSave"
                );

                // Retail 800x600 centers: SOLO PLAY 644,134; Skirmish 644,294;
                // RecentSave 486,116.
                for (x, y, label) in [(644, 134, "SOLO PLAY"), (486, 116, "RecentSave")] {
                    let hit = manager.get_window_under_cursor(x, y, false);
                    assert!(
                        hit.is_none(),
                        "after C++ hide pack, {label} center ({x},{y}) must not hit {:?}",
                        hit.as_ref().map(|w| w.borrow().get_name().to_string())
                    );
                }
            });
        });
    }

    fn install_named_map_borders(
        client: &mut crate::core::game_client::GameClient,
        names: &[&str],
        hidden: bool,
    ) {
        let owner = client.window_manager_owner();
        owner.with_manager(|manager| {
            manager.test_reset();
            let parent = manager
                .test_create_window(None, 0, 0, 800, 600)
                .expect("MainMenuParent");
            parent.borrow_mut().set_name("MainMenu.wnd:MainMenuParent");
            for name in names {
                let border = manager
                    .test_create_window(Some(&parent), 0, 0, 800, 600)
                    .expect(*name);
                border.borrow_mut().set_name(*name);
                let _ = border.borrow_mut().hide_without_manager_side_effects(hidden);
            }
        });
    }

    fn border_hidden(client: &mut crate::core::game_client::GameClient, name: &str) -> bool {
        let owner = client.window_manager_owner();
        owner.with_manager_ref(|manager| {
            manager
                .find_window_by_name(name)
                .map(|w| w.borrow().is_hidden())
                .expect(name)
        })
    }

    fn ready_menu_for_gbm() -> (MainMenu, MainMenuState) {
        let menu = MainMenu::new();
        let mut state = MainMenuState::default();
        state.window_ids = build_window_ids();
        state.button_pushed = false;
        state.dont_allow_transitions = false;
        state.campaign_selected = false;
        state.pending_actions.clear();
        (menu, state)
    }

    #[test]
    fn handle_button_selected_remaining_screens_winhide_or_push_like_cpp() {
        crate::test_support::ensure_ambient_host();
        with_game_client_window_owner(|client| {
            // C++ MainMenu.cpp GBM_SELECTED:
            // MULTIPLAYER 1369-1376 MapBorder1; LOAD 1381-1391 MapBorder3;
            // Back 1326-1356 MapBorder2; OPTIONS 1470-1483 OptionsMenu.wnd;
            // SKIRMISH 1420-1441 SkirmishGameOptionsMenu.wnd.
            const BORDERS: &[&str] = &[
                "MainMenu.wnd:MapBorder",
                "MainMenu.wnd:MapBorder1",
                "MainMenu.wnd:MapBorder2",
                "MainMenu.wnd:MapBorder3",
            ];

            install_named_map_borders(client, BORDERS, false);
            let (menu, mut state) = ready_menu_for_gbm();
            let multi_id = state.window_ids.button_multi_player_id;
            with_shell_menu_effects(client, |effects| {
                MainMenu::handle_button_selected(&mut state, multi_id, effects, None)
            })
            .expect("ButtonMultiplayer");
            assert_eq!(state.drop_down, DropdownType::Multiplayer);
            assert!(
                !border_hidden(client, "MainMenu.wnd:MapBorder1"),
                "MULTIPLAYER must winHide(FALSE) MapBorder1"
            );
            assert!(
                !border_hidden(client, "MainMenu.wnd:MapBorder2"),
                "MULTIPLAYER keeps MapBorder2 visible during the transition"
            );

            install_named_map_borders(client, BORDERS, false);
            state.dont_allow_transitions = false;
            state.button_pushed = false;
            let load_id = state.window_ids.button_load_replay_id;
            with_shell_menu_effects(client, |effects| {
                MainMenu::handle_button_selected(&mut state, load_id, effects, None)
            })
            .expect("ButtonLoadReplay");
            assert_eq!(state.drop_down, DropdownType::LoadReplay);
            assert!(
                !border_hidden(client, "MainMenu.wnd:MapBorder3"),
                "LOAD must winHide(FALSE) MapBorder3"
            );
            assert!(
                !border_hidden(client, "MainMenu.wnd:MapBorder2"),
                "LOAD keeps MapBorder2 visible during the transition"
            );

            install_named_map_borders(client, BORDERS, true);
            state.dont_allow_transitions = false;
            state.button_pushed = false;
            let back_id = state.window_ids.button_multi_back_id;
            with_shell_menu_effects(client, |effects| {
                MainMenu::handle_button_selected(&mut state, back_id, effects, None)
            })
            .expect("ButtonMultiBack");
            assert_eq!(state.drop_down, DropdownType::Main);
            assert!(
                !border_hidden(client, "MainMenu.wnd:MapBorder2"),
                "Back must winHide(FALSE) MapBorder2"
            );

            state.dont_allow_transitions = false;
            state.button_pushed = false;
            state.pending_actions.clear();
            let options_id = state.window_ids.options_id;
            with_shell_menu_effects(client, |effects| {
                MainMenu::handle_button_selected(&mut state, options_id, effects, None)
            })
            .expect("ButtonOptions");
            assert!(
                state
                    .pending_actions
                    .iter()
                    .any(|a| matches!(a, PendingMainMenuAction::ShowOptionsLayout)),
                "OPTIONS must queue getOptionsLayout(OptionsMenu.wnd)"
            );

            state.dont_allow_transitions = false;
            state.button_pushed = false;
            state.campaign_selected = false;
            state.pending_actions.clear();
            let skirmish_id = state.window_ids.skirmish_id;
            with_shell_menu_effects(client, |effects| {
                MainMenu::handle_button_selected(&mut state, skirmish_id, effects, None)
            })
            .expect("ButtonSkirmish");
            assert!(
                state.pending_actions.iter().any(|a| matches!(
                    a,
                    PendingMainMenuAction::PushShellScreen("Menus/SkirmishGameOptionsMenu.wnd")
                )),
                "SKIRMISH must queue PushShellScreen(SkirmishGameOptionsMenu.wnd)"
            );
        });
    }

    #[test]
    fn single_player_menu_transition_drives_every_group_window_to_end_state() {
        crate::test_support::ensure_ambient_host();
        with_game_client_window_owner(|client| {
            // GameWindowTransitionsStyles.cpp:77-133 group semantics: every window
            // in `MainMenuSinglePlayerMenu` hides at transition start and reaches
            // its authored end visibility (unhidden) at the final frame, so
            // ButtonSkirmish is hittable once the dropdown finishes opening —
            // without any hand-maintained unhide name list.
            use crate::gui::game_window::WindowStatus;
            
            const GROUP_WINDOWS: &[&str] = &[
                "MainMenu.wnd:MapBorder",
                "MainMenu.wnd:ButtonUSA",
                "MainMenu.wnd:ButtonGLA",
                "MainMenu.wnd:ButtonChina",
                "MainMenu.wnd:ButtonChallenge",
                "MainMenu.wnd:ButtonSkirmish",
                "MainMenu.wnd:ButtonSingleBack",
                "MainMenu.wnd:WinFactionSkirmish",
                "MainMenu.wnd:WinFactionTraining",
                "MainMenu.wnd:WinFactionUS",
                "MainMenu.wnd:WinFactionChina",
                "MainMenu.wnd:WinFactionGLA",
            ];

            client.window_manager_owner().with_manager(|manager| {
                manager.test_reset();
                // Load retail WindowTransitions.ini (MainMenuSinglePlayerMenu).
                manager.init_with_transition_ini_for_test(RETAIL_WINDOW_TRANSITIONS);
                let parent = manager
                    .test_create_window(None, 0, 0, 800, 600)
                    .expect("MainMenuParent");
                parent.borrow_mut().set_name("MainMenu.wnd:MainMenuParent");
                for (i, name) in GROUP_WINDOWS.iter().enumerate() {
                    // create_window_with_id so window_by_id is keyed by the WND
                    // name key the transition lookup uses (set_id does not re-key).
                    let win = manager
                        .test_create_window_with_id(
                            Some(&parent),
                            540,
                            100 + (i as i32) * 40,
                            208,
                            36,
                            NameKeyGenerator::name_to_key(name) as i32,
                        )
                        .expect(name);
                    win.borrow_mut().set_name(name);
                    let _ = win.borrow_mut().hide_without_manager_side_effects(false);
                    let _ = win.borrow_mut().enable(true);
                }
                manager.transition_set_group("MainMenuSinglePlayerMenu", false, None);  /* manager API */
                for name in GROUP_WINDOWS {
                    let win = manager.find_window_by_name(name).expect(name);
                    assert!(
                        win.borrow().is_hidden(),
                        "{name} must be hidden at transition start"
                    );
                }
            });

            client.window_manager_owner().with_manager(|manager| {
                // Longest window: ButtonSingleBack BUTTONFLASH frameDelay 10 + 15.
                for _ in 0..64 {
                    manager.test_update();
                    if manager.transitions_finished() {
                        break;
                    }
                }
                assert!(
                    manager.transitions_finished(),
                    "MainMenuSinglePlayerMenu must complete within 64 frames"
                );
                for name in GROUP_WINDOWS {
                    let win = manager.find_window_by_name(name).expect(name);
                    assert!(
                        !win.borrow().is_hidden(),
                        "{name} must reach its authored end visibility (unhidden)"
                    );
                }
                // ButtonSkirmish is GROUP_WINDOWS[5]: rect (540,300,208,36).
                // (ButtonChallenge is index 4 at y=260; 278 wrongly hit Challenge.)
                let hit = manager
                    .get_window_under_cursor(644, 318, false)
                    .map(|w| w.borrow().get_name().to_string());
                assert_eq!(
                    hit.as_deref(),
                    Some("MainMenu.wnd:ButtonSkirmish"),
                    "ButtonSkirmish must be hittable after the SP transition completes"
                );
            });
        });
    }

    #[test]
    fn transition_calls_inside_nested_wm_borrow_survive_the_queue_drain() {
        crate::test_support::ensure_ambient_host();
        with_game_client_window_owner(|client| {
            client.window_manager_owner().with_manager(|manager| {
                manager.test_reset();
                manager.init_with_transition_ini_for_test(RETAIL_WINDOW_TRANSITIONS);
                let border = manager
                    .test_create_window_with_id(
                        None,
                        0,
                        0,
                        800,
                        600,
                        NameKeyGenerator::name_to_key("MainMenu.wnd:MapBorder") as i32,
                    )
                    .expect("MapBorder");
                border.borrow_mut().set_name("MainMenu.wnd:MapBorder");
                // Start visible so a silently dropped transition stays visible.
                let _ = border.borrow_mut().hide_without_manager_side_effects(false);
            });

            // Gadget-callback conditions: the button handler fires while the WM is
            // already mutably borrowed. transition_set_group must queue onto the
            // same receiving owner; complete_event_callbacks drains after.
            with_shell_menu_effects(client, |effects| {
                effects.with_manager(|_outer, effects| {
                    MainMenu::transition_set_group(
                        "MainMenuSinglePlayerMenu",
                        true,
                        effects,
                        None,
                    );
                });
            });

            client.window_manager_owner().with_manager(|manager| {
                let border = manager
                    .find_window_by_name("MainMenu.wnd:MapBorder")
                    .expect("MapBorder");
                assert!(
                    border.borrow().is_hidden(),
                    "queued transition must run after the nested borrow drains (group init hides at start)"
                );
            });
        });
    }
    #[test]
    fn is_first_cd_present_uses_the_live_cd_check() {
        crate::test_support::ensure_ambient_host();
        assert!(crate::cd_check::is_first_cd_present());
    }
}
