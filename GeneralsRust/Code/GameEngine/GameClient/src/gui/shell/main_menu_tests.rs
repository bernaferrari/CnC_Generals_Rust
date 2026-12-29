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
            runtime_global_data::write().files.pending_file = "Maps\\Legacy\\Runtime.map".to_string();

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
            assert_eq!(runtime_global_data::read().files.pending_file, selected_map);
        });
    }

    #[test]
    fn challenge_campaign_start_defers_map_publication_and_game_start() {
        crate::test_support::ensure_ambient_host();
        with_campaign_start_global_data_restored(|| {
            let selected_map = "Maps\\Campaign\\ChallengeExpected.map";
            let ini_global = game_engine::common::ini::ini_game_data::ensure_global_data();
            ini_global.write().pending_file = "Maps\\Legacy\\Ini.map".to_string();
            runtime_global_data::write().files.pending_file = "Maps\\Legacy\\Runtime.map".to_string();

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
                runtime_global_data::read().files.pending_file,
                "Maps\\Legacy\\Runtime.map"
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
            game_engine::common::ini::ini_game_data::ensure_global_data().write().display.windowed = false;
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
    fn is_first_cd_present_uses_the_live_cd_check() {
        crate::test_support::ensure_ambient_host();
        assert!(crate::cd_check::is_first_cd_present());
    }
}
