impl ScriptCallbackRegistry {
    /// Populate the registry with all default GUI callback name-to-function
    /// mappings, matching the C++ `FunctionLexicon::init()` tables exactly.
    ///
    /// PARITY_NOTE: mirrors C++ `FunctionLexicon.cpp` table loading in `init()`:
    ///   - `gameWinDrawTable`      → `register_win_draw`
    ///   - `gameWinSystemTable`    → `register_win_system`
    ///   - `gameWinInputTable`     → `register_win_input`
    ///   - `gameWinTooltipTable`   → `register_win_tooltip`
    ///   - `winLayoutInitTable`    → `register_layout_init`
    ///   - `winLayoutUpdateTable`  → `register_layout_update`
    ///   - `winLayoutShutdownTable`→ `register_layout_shutdown`
    ///
    /// Callback names are case-sensitive and must match the strings used in
    /// `.wnd` files and the C++ `FunctionLexicon` tables exactly.
    ///
    /// The closures registered here use simplified signatures that match the
    /// registry's typed callback types.  Where a concrete Rust handler exists
    /// (e.g. `challenge_menu_system`), the closure forwards to it; otherwise
    /// a stub is registered only for callbacks that are intentionally deferred
    /// with GameNetwork or known legacy no-op/default handlers.
    pub fn populate_defaults(&mut self) {
        self.populate_win_draw_table();
        self.populate_win_system_table();
        self.populate_win_input_table();
        self.populate_win_tooltip_table();
        self.populate_layout_init_table();
        self.populate_layout_update_table();
        self.populate_layout_shutdown_table();
    }

    fn populate_win_draw_table(&mut self) {
        self.register_win_draw("IMECandidateMainDraw", cb::ime_candidate_main_draw);
        self.register_win_draw("IMECandidateTextAreaDraw", cb::ime_candidate_text_area_draw);
    }

    fn populate_win_system_table(&mut self) {
        self.register_win_system(
            "PassSelectedButtonsToParentSystem",
            |_win, _msg, _d1, _d2| WindowMsgHandled::Ignored,
        );
        self.register_win_system("PassMessagesToParentSystem", |_win, _msg, _d1, _d2| {
            WindowMsgHandled::Ignored
        });
        self.register_win_system("GameWinDefaultSystem", |_win, _msg, _d1, _d2| {
            WindowMsgHandled::Ignored
        });

        self.register_win_system_with_effects(
            "GadgetPushButtonSystem",
            |window, msg, d1, d2, effects| gadget_push_button_system(window, msg, d1, d2, effects),
        );
        self.register_win_system_with_effects(
            "GadgetCheckBoxSystem",
            |window, msg, d1, d2, effects| gadget_check_box_system(window, msg, d1, d2, effects),
        );
        self.register_win_system_with_effects(
            "GadgetRadioButtonSystem",
            |window, msg, d1, d2, effects| gadget_radio_button_system(window, msg, d1, d2, effects),
        );
        self.register_win_system_with_effects(
            "GadgetTabControlSystem",
            |window, msg, d1, d2, effects| gadget_tab_control_system(window, msg, d1, d2, effects),
        );
        self.register_win_system_with_effects(
            "GadgetListBoxSystem",
            |window, msg, d1, d2, effects| gadget_list_box_system(window, msg, d1, d2, effects),
        );
        self.register_win_system_with_effects(
            "GadgetComboBoxSystem",
            |window, msg, d1, d2, effects| gadget_combo_box_system(window, msg, d1, d2, effects),
        );
        self.register_win_system_with_effects(
            "GadgetHorizontalSliderSystem",
            |window, msg, d1, d2, effects| {
                gadget_horizontal_slider_system(window, msg, d1, d2, effects)
            },
        );
        self.register_win_system_with_effects(
            "GadgetVerticalSliderSystem",
            |window, msg, d1, d2, effects| {
                gadget_vertical_slider_system(window, msg, d1, d2, effects)
            },
        );
        self.register_win_system_with_effects(
            "GadgetProgressBarSystem",
            |window, msg, d1, d2, effects| gadget_progress_bar_system(window, msg, d1, d2, effects),
        );
        self.register_win_system_with_effects(
            "GadgetStaticTextSystem",
            |window, msg, d1, d2, effects| gadget_static_text_system(window, msg, d1, d2, effects),
        );
        self.register_win_system_with_effects(
            "GadgetTextEntrySystem",
            |window, msg, d1, d2, effects| gadget_text_entry_system(window, msg, d1, d2, effects),
        );

        self.register_win_system_with_effects(
            "MessageBoxSystem",
            |window, msg, d1, d2, effects| message_box_system(window, msg, d1, d2, effects),
        );
        self.register_win_system_with_effects(
            "QuitMessageBoxSystem",
            |window, msg, d1, d2, effects| quit_message_box_system(window, msg, d1, d2, effects),
        );
        self.register_win_system_with_effects(
            "ExtendedMessageBoxSystem",
            |window, msg, d1, d2, effects| {
                extended_message_box_system(window, msg, d1, d2, effects)
            },
        );

        self.register_win_system_with_effects("MOTDSystem", |window, msg, d1, d2, effects| {
            effects.with_manager(|manager, effects| cb::motd_system(window, msg, d1, d2, manager, effects.window_manager_owner))
        });

        self.register_win_system_with_effects("MainMenuSystem", |window, msg, d1, d2, effects| {
            main_menu_system(window, msg, d1, d2, effects)
        });
        self.register_win_system_with_effects(
            "OptionsMenuSystem",
            |window, msg, d1, d2, effects| options_menu_system(window, msg, d1, d2, effects),
        );
        self.register_win_system_with_effects(
            "SinglePlayerMenuSystem",
            |window, msg, d1, d2, effects| single_player_menu_system(window, msg, d1, d2, effects),
        );
        self.register_win_system_with_effects("QuitMenuSystem", |window, msg, d1, d2, effects| {
            cb::quit_menu_system(window, msg, d1, d2, effects)
        });
        self.register_win_system_with_effects(
            "MapSelectMenuSystem",
            |window, msg, d1, d2, effects| map_select_menu_system(window, msg, d1, d2, effects),
        );
        self.register_win_system_with_effects(
            "ReplayMenuSystem",
            |window, msg, d1, d2, effects| cb::replay_menu_system(window, msg, d1, d2, effects),
        );
        self.register_win_system_with_effects(
            "CreditsMenuSystem",
            |window, msg, d1, d2, effects| credits_menu_system(window, msg, d1, d2, effects),
        );
        self.register_win_system_with_effects(
            "LanLobbyMenuSystem",
            |window, msg, d1, d2, effects| lan_lobby_menu_system(window, msg, d1, d2, effects),
        );
        self.register_win_system_with_effects(
            "LanGameOptionsMenuSystem",
            |window, msg, d1, d2, effects| {
                cb::lan_game_options_menu_system(window, msg, d1, d2, effects)
            },
        );
        self.register_win_system_with_effects(
            "LanMapSelectMenuSystem",
            |window, msg, d1, d2, effects| {
                effects.with_manager(|manager, effects| {
                    cb::lan_map_select_menu_system(window, msg, d1, d2, manager, effects)
                })
            },
        );
        self.register_win_system_with_effects(
            "SkirmishGameOptionsMenuSystem",
            |window, msg, d1, d2, effects| {
                cb::skirmish_game_options_menu_system(window, msg, d1, d2, effects)
            },
        );
        self.register_win_system_with_effects(
            "SkirmishMapSelectMenuSystem",
            |window, msg, d1, d2, effects| {
                effects.with_manager(|manager, effects| {
                    cb::skirmish_map_select_menu_system(window, msg, d1, d2, manager, effects)
                })
            },
        );
        self.register_win_system_with_effects(
            "ChallengeMenuSystem",
            |window, msg, d1, d2, effects| cb::challenge_menu_system(window, msg, d1, d2, effects),
        );
        self.register_win_system_with_effects(
            "SaveLoadMenuSystem",
            |window, msg, d1, d2, effects| cb::save_load_menu_system(window, msg, d1, d2, effects),
        );
        self.register_win_system_with_effects(
            "PopupCommunicatorSystem",
            |window, msg, d1, d2, effects| {
                effects.with_manager(|manager, effects| {
                    cb::popup_communicator_system(window, msg, d1, d2, manager, effects)
                })
            },
        );
        self.register_win_system("PopupBuddyNotificationSystem", |_win, _msg, _d1, _d2| {
            WindowMsgHandled::Ignored
        });
        self.register_win_system_with_effects(
            "PopupReplaySystem",
            |window, msg, d1, d2, effects| {
                effects.with_manager(|manager, effects| {
                    cb::popup_replay_system(window, msg, d1, d2, manager, effects)
                })
            },
        );
        self.register_win_system_with_effects(
            "KeyboardOptionsMenuSystem",
            |window, msg, d1, d2, effects| {
                cb::keyboard_options_menu_system(window, msg, d1, d2, effects)
            },
        );

        // WOL/GameSpy callback bindings.  Offline builds use the same
        // fail-closed stubs as the original deferred network path; online_ui
        // selects the concrete callback ports.
        register_online_system!(self, "WOLLadderScreenSystem", cb::wol_ladder_screen_system);
        register_online_system!(self, "WOLLoginMenuSystem", cb::wol_login_menu_system);
        register_online_system!(self, "WOLLocaleSelectSystem", cb::wol_locale_select_system);
        register_online_system!(self, "WOLLobbyMenuSystem", cb::wol_lobby_menu_system);
        register_online_system!(
            self,
            "WOLGameSetupMenuSystem",
            cb::wol_game_setup_menu_system
        );
        register_online_system!(
            self,
            "WOLMapSelectMenuSystem",
            cb::wol_map_select_menu_system
        );
        register_online_system!(self, "WOLBuddyOverlaySystem", cb::wol_buddy_overlay_system);
        register_online_system!(
            self,
            "WOLBuddyOverlayRCMenuSystem",
            cb::wol_buddy_overlay_rc_menu_system
        );
        register_online_system!(
            self,
            "RCGameDetailsMenuSystem",
            cb::rc_game_details_menu_system
        );
        register_online_system!(
            self,
            "GameSpyPlayerInfoOverlaySystem",
            cb::popup_player_info_system
        );
        register_online_system!(
            self,
            "WOLMessageWindowSystem",
            cb::wol_message_window_system
        );
        register_online_system!(
            self,
            "WOLQuickMatchMenuSystem",
            cb::wol_quick_match_menu_system
        );
        register_online_system!(self, "WOLWelcomeMenuSystem", cb::wol_welcome_menu_system);
        register_online_system!(self, "WOLStatusMenuSystem", cb::wol_status_menu_system);
        register_online_system!(
            self,
            "WOLQMScoreScreenSystem",
            cb::wol_qm_score_screen_system
        );
        register_online_system!(
            self,
            "WOLCustomScoreScreenSystem",
            cb::wol_custom_score_screen_system
        );
        register_online_system!(
            self,
            "NetworkDirectConnectSystem",
            cb::network_direct_connect_system
        );
        register_online_system!(self, "PopupHostGameSystem", cb::popup_host_game_system);
        register_online_system!(self, "PopupJoinGameSystem", cb::popup_join_game_system);
        register_online_system!(
            self,
            "PopupLadderSelectSystem",
            cb::popup_ladder_select_system
        );

        self.register_win_system_with_effects(
            "InGamePopupMessageSystem",
            |window, msg, d1, d2, effects| {
                cb::in_game_popup_message_system_with_sink(window, msg, d1, d2, effects)
            },
        );

        self.register_win_system_with_effects(
            "ControlBarSystem",
            |window, msg, d1, d2, effects| control_bar_system(window, msg, d1, d2, effects),
        );
        self.register_win_system_with_effects(
            "ControlBarObserverSystem",
            |window, msg, d1, d2, effects| {
                control_bar_observer_system(window, msg, d1, d2, effects)
            },
        );
        self.register_win_system_with_effects(
            "IMECandidateWindowSystem",
            |window, msg, d1, d2, effects| cb::ime_candidate_window_system(window, msg, d1, d2),
        );
        self.register_win_system_with_effects(
            "ReplayControlSystem",
            |window, msg, d1, d2, effects| cb::replay_control_system(window, msg, d1, d2),
        );

        self.register_win_system_with_effects(
            "InGameChatSystem",
            |window, msg, d1, d2, effects| in_game_chat_system(window, msg, d1, d2, effects),
        );
        self.register_win_system_with_effects(
            "DisconnectControlSystem",
            |window, msg, d1, d2, effects| disconnect_control_system(window, msg, d1, d2, effects),
        );
        self.register_win_system_with_effects("DiplomacySystem", |window, msg, d1, d2, effects| {
            diplomacy_system(window, msg, d1, d2, effects)
        });
        self.register_win_system_with_effects(
            "GeneralsExpPointsSystem",
            |window, msg, d1, d2, effects| {
                cb::generals_exp_points_system(window, msg, d1, d2, effects)
            },
        );
        self.register_win_system_with_effects(
            "DifficultySelectSystem",
            |window, msg, d1, d2, effects| {
                cb::difficulty_select_system(window, msg, d1, d2, effects)
            },
        );
        self.register_win_system_with_effects(
            "IdleWorkerSystem",
            |window, msg, d1, d2, effects| idle_worker_system(window, msg, d1, d2, effects),
        );
        self.register_win_system_with_effects(
            "EstablishConnectionsControlSystem",
            |window, msg, d1, d2, effects| {
                establish_connections_control_system(window, msg, d1, d2, effects)
            },
        );
        self.register_win_system_with_effects(
            "GameInfoWindowSystem",
            |window, msg, d1, d2, effects| cb::game_info_window_system(window, msg, d1, d2),
        );
        self.register_win_system_with_effects(
            "ScoreScreenSystem",
            |window, msg, d1, d2, effects| cb::score_screen_system(window, msg, d1, d2, effects),
        );
        self.register_win_system_with_effects(
            "DownloadMenuSystem",
            |window, msg, d1, d2, effects| cb::download_menu_system(window, msg, d1, d2, effects),
        );
    }

    fn populate_win_input_table(&mut self) {
        self.register_win_input("GameWinDefaultInput", |_win, _msg, _d1, _d2| {
            WindowMsgHandled::Ignored
        });
        self.register_win_input("GameWinBlockInput", |_win, _msg, _d1, _d2| {
            WindowMsgHandled::Handled
        });

        self.register_win_input_with_effects(
            "GadgetPushButtonInput",
            |window, msg, d1, d2, effects| gadget_push_button_input(window, msg, d1, d2, effects),
        );
        self.register_win_input_with_effects(
            "GadgetCheckBoxInput",
            |window, msg, d1, d2, effects| gadget_check_box_input(window, msg, d1, d2, effects),
        );
        self.register_win_input_with_effects(
            "GadgetRadioButtonInput",
            |window, msg, d1, d2, effects| gadget_radio_button_input(window, msg, d1, d2, effects),
        );
        self.register_win_input_with_effects(
            "GadgetTabControlInput",
            |window, msg, d1, d2, effects| gadget_tab_control_input(window, msg, d1, d2, effects),
        );
        self.register_win_input_with_effects(
            "GadgetListBoxInput",
            |window, msg, d1, d2, effects| gadget_list_box_input(window, msg, d1, d2, effects),
        );
        self.register_win_input_with_effects(
            "GadgetListBoxMultiInput",
            |window, msg, d1, d2, effects| {
                gadget_list_box_multi_input(window, msg, d1, d2, effects)
            },
        );
        self.register_win_input_with_effects(
            "GadgetComboBoxInput",
            |window, msg, d1, d2, effects| gadget_combo_box_input(window, msg, d1, d2, effects),
        );
        self.register_win_input_with_effects(
            "GadgetHorizontalSliderInput",
            |window, msg, d1, d2, effects| {
                gadget_horizontal_slider_input(window, msg, d1, d2, effects)
            },
        );
        self.register_win_input_with_effects(
            "GadgetVerticalSliderInput",
            |window, msg, d1, d2, effects| {
                gadget_vertical_slider_input(window, msg, d1, d2, effects)
            },
        );
        self.register_win_input_with_effects(
            "GadgetStaticTextInput",
            |window, msg, d1, d2, effects| gadget_static_text_input(window, msg, d1, d2, effects),
        );
        self.register_win_input_with_effects(
            "GadgetTextEntryInput",
            |window, msg, d1, d2, effects| gadget_text_entry_input(window, msg, d1, d2, effects),
        );

        self.register_win_input_with_effects("MainMenuInput", |window, msg, d1, d2, effects| {
            main_menu_input(window, msg, d1, d2, effects)
        });
        self.register_win_input_with_effects(
            "MapSelectMenuInput",
            |window, msg, d1, d2, effects| map_select_menu_input(window, msg, d1, d2, effects),
        );
        self.register_win_input_with_effects("OptionsMenuInput", |window, msg, d1, d2, effects| {
            options_menu_input(window, msg, d1, d2, effects)
        });
        self.register_win_input_with_effects(
            "SinglePlayerMenuInput",
            |window, msg, d1, d2, effects| single_player_menu_input(window, msg, d1, d2, effects),
        );
        self.register_win_input_with_effects(
            "LanLobbyMenuInput",
            |window, msg, d1, d2, effects| lan_lobby_menu_input(window, msg, d1, d2, effects),
        );
        self.register_win_input_with_effects("ReplayMenuInput", |window, msg, d1, d2, effects| {
            cb::replay_menu_input(window, msg, d1, d2, effects)
        });
        self.register_win_input_with_effects("CreditsMenuInput", |window, msg, d1, d2, effects| {
            credits_menu_input(window, msg, d1, d2, effects)
        });
        self.register_win_input_with_effects(
            "KeyboardOptionsMenuInput",
            |window, msg, d1, d2, effects| {
                cb::keyboard_options_menu_input(window, msg, d1, d2, effects)
            },
        );
        self.register_win_input_with_effects(
            "PopupCommunicatorInput",
            |window, msg, d1, d2, effects| {
                effects.with_manager(|manager, effects| {
                    cb::popup_communicator_input(window, msg, d1, d2, manager, effects)
                })
            },
        );
        self.register_win_input_with_effects(
            "LanGameOptionsMenuInput",
            |window, msg, d1, d2, effects| {
                cb::lan_game_options_menu_input(window, msg, d1, d2, effects)
            },
        );
        self.register_win_input_with_effects(
            "LanMapSelectMenuInput",
            |window, msg, d1, d2, effects| {
                cb::lan_map_select_menu_input(window, msg, d1, d2, effects)
            },
        );
        self.register_win_input_with_effects(
            "SkirmishGameOptionsMenuInput",
            |window, msg, d1, d2, effects| {
                cb::skirmish_game_options_menu_input(window, msg, d1, d2, effects)
            },
        );
        self.register_win_input_with_effects(
            "SkirmishMapSelectMenuInput",
            |window, msg, d1, d2, effects| {
                cb::skirmish_map_select_menu_input(window, msg, d1, d2, effects)
            },
        );
        self.register_win_input_with_effects(
            "ChallengeMenuInput",
            |window, msg, d1, d2, effects| cb::challenge_menu_input(window, msg, d1, d2, effects),
        );

        // WOL/GameSpy callback bindings.  Offline builds use the same
        // fail-closed stubs as the original deferred network path.
        register_online_input!(self, "WOLLadderScreenInput", cb::wol_ladder_screen_input);
        register_online_input!(self, "WOLLoginMenuInput", cb::wol_login_menu_input);
        register_online_input!(self, "WOLLocaleSelectInput", cb::wol_locale_select_input);
        register_online_input!(self, "WOLLobbyMenuInput", cb::wol_lobby_menu_input);
        register_online_input!(self, "WOLGameSetupMenuInput", cb::wol_game_setup_menu_input);
        register_online_input!(self, "WOLMapSelectMenuInput", cb::wol_map_select_menu_input);
        register_online_input!(self, "WOLBuddyOverlayInput", cb::wol_buddy_overlay_input);
        register_online_input!(
            self,
            "GameSpyPlayerInfoOverlayInput",
            cb::popup_player_info_input
        );
        register_online_input!(self, "WOLMessageWindowInput", cb::wol_message_window_input);
        register_online_input!(
            self,
            "WOLQuickMatchMenuInput",
            cb::wol_quick_match_menu_input
        );
        register_online_input!(self, "WOLWelcomeMenuInput", cb::wol_welcome_menu_input);
        register_online_input!(self, "WOLStatusMenuInput", cb::wol_status_menu_input);
        register_online_input!(self, "WOLQMScoreScreenInput", cb::wol_qm_score_screen_input);
        register_online_input!(
            self,
            "WOLCustomScoreScreenInput",
            cb::wol_custom_score_screen_input
        );
        register_online_input!(
            self,
            "NetworkDirectConnectInput",
            cb::network_direct_connect_input
        );
        register_online_input!(self, "PopupHostGameInput", cb::popup_host_game_input);
        register_online_input!(self, "PopupJoinGameInput", cb::popup_join_game_input);
        register_online_input!(
            self,
            "PopupLadderSelectInput",
            cb::popup_ladder_select_input
        );

        self.register_win_input_with_effects(
            "InGamePopupMessageInput",
            |window, msg, d1, d2, effects| {
                cb::in_game_popup_message_input(window, msg, d1, d2, effects)
            },
        );

        self.register_win_input_with_effects("ControlBarInput", |window, msg, d1, d2, effects| {
            control_bar_input(window, msg, d1, d2, effects)
        });
        self.register_win_input_with_effects(
            "ReplayControlInput",
            |window, msg, d1, d2, effects| cb::replay_control_input(window, msg, d1, d2),
        );

        self.register_win_input_with_effects("InGameChatInput", |window, msg, d1, d2, effects| {
            in_game_chat_input(window, msg, d1, d2, effects)
        });
        self.register_win_input_with_effects(
            "DisconnectControlInput",
            |window, msg, d1, d2, effects| default_input_callback(window, msg, d1, d2),
        );
        self.register_win_input_with_effects("DiplomacyInput", |window, msg, d1, d2, effects| {
            diplomacy_input(window, msg, d1, d2, effects)
        });
        self.register_win_input_with_effects(
            "EstablishConnectionsControlInput",
            |window, msg, d1, d2, effects| default_input_callback(window, msg, d1, d2),
        );
        self.register_win_input_with_effects("LeftHUDInput", |window, msg, d1, d2, effects| {
            left_hud_input(window, msg, d1, d2, effects)
        });
        self.register_win_input_with_effects("ScoreScreenInput", |window, msg, d1, d2, effects| {
            cb::score_screen_input(window, msg, d1, d2, effects)
        });
        self.register_win_input_with_effects(
            "SaveLoadMenuInput",
            |window, msg, d1, d2, effects| cb::save_load_menu_input(window, msg, d1, d2, effects),
        );
        self.register_win_input_with_effects(
            "BeaconWindowInput",
            |window, msg, d1, d2, effects| cb::beacon_window_input(window, msg, d1, d2, effects),
        );
        self.register_win_input_with_effects(
            "DifficultySelectInput",
            |window, msg, d1, d2, effects| {
                cb::difficulty_select_input(window, msg, d1, d2, effects)
            },
        );
        self.register_win_input_with_effects("PopupReplayInput", |window, msg, d1, d2, effects| {
            cb::popup_replay_input(window, msg, d1, d2, effects)
        });
        self.register_win_input_with_effects(
            "GeneralsExpPointsInput",
            |window, msg, d1, d2, effects| {
                cb::generals_exp_points_input(window, msg, d1, d2, effects)
            },
        );
        self.register_win_input_with_effects(
            "DownloadMenuInput",
            |window, msg, d1, d2, effects| cb::download_menu_input(window, msg, d1, d2, effects),
        );
        self.register_win_input_with_effects(
            "IMECandidateWindowInput",
            |window, msg, d1, d2, effects| cb::ime_candidate_window_input(window, msg, d1, d2),
        );
    }

    fn populate_win_tooltip_table(&mut self) {
        self.register_win_tooltip("GameWinDefaultTooltip", |_win, _time, _mouse| {});
    }

    fn populate_layout_init_table(&mut self) {
        self.layout_init.insert(
            "MainMenuInit".into(),
            Box::new(|layout, effects| {
                if let Err(err) =
                    effects.with_main_menu(|menu, effects| menu.init(layout, None, effects))
                {
                    log::warn!("MainMenuInit failed: {}", err);
                }
            }),
        );
        self.register_layout_init("OptionsMenuInit", options_menu_init);
        self.register_layout_init("SaveLoadMenuInit", |layout, effects| {
            cb::save_load_menu_init(layout, None, effects)
        });
        self.layout_init.insert(
            "SaveLoadMenuFullScreenInit".into(),
            Box::new(|layout, effects| cb::save_load_menu_full_screen_init(layout, None, effects)),
        );
        self.register_layout_init("PopupCommunicatorInit", |layout, effects| {
            effects.with_manager(|manager, effects| {
                cb::popup_communicator_init(layout, None, manager, effects)
            })
        });
        self.register_layout_init("KeyboardOptionsMenuInit", |layout, effects| {
            cb::keyboard_options_menu_init(layout, None, effects)
        });
        self.layout_init.insert(
            "SinglePlayerMenuInit".into(),
            Box::new(|layout, effects| {
                let _ = effects.with_single_player_menu(|menu, effects| {
                    menu.init_with_effects(layout, None, effects)
                });
            }),
        );
        self.layout_init.insert(
            "MapSelectMenuInit".into(),
            Box::new(|layout, effects| {
                if let Err(error) = effects.with_map_select_menu(|menu, effects| {
                    menu.init_with_effects(layout, None, effects)
                }) {
                    log::warn!("MapSelectMenuInit failed: {error}");
                }
            }),
        );
        self.layout_init.insert(
            "LanLobbyMenuInit".into(),
            Box::new(|layout, effects| {
                if let Err(error) = effects.with_lan_lobby_menu(|menu, effects| {
                    menu.init_with_effects(layout, None, effects)
                }) {
                    log::warn!("LanLobbyMenuInit failed: {error}");
                }
            }),
        );
        self.layout_init.insert(
            "ReplayMenuInit".into(),
            Box::new(|layout, effects| cb::replay_menu_init(layout, None, effects)),
        );
        self.layout_init.insert(
            "CreditsMenuInit".into(),
            Box::new(|layout, effects| {
                if let Err(error) = effects.with_credits_menu(|menu, effects| {
                    menu.init_with_effects(layout, None, effects)
                }) {
                    log::warn!("CreditsMenuInit failed: {error}");
                }
            }),
        );
        self.register_layout_init("LanGameOptionsMenuInit", |layout, effects| {
            cb::lan_game_options_menu_init(layout, None, effects)
        });
        self.register_layout_init("LanMapSelectMenuInit", |layout, effects| {
            cb::lan_map_select_menu_init(layout, None, effects)
        });
        self.layout_init.insert(
            "SkirmishGameOptionsMenuInit".into(),
            Box::new(|layout, effects| cb::skirmish_game_options_menu_init(layout, None, effects)),
        );
        self.register_layout_init("SkirmishMapSelectMenuInit", |layout, effects| {
            cb::skirmish_map_select_menu_init(layout, None, effects)
        });
        self.layout_init.insert(
            "ChallengeMenuInit".into(),
            Box::new(|layout, effects| cb::challenge_menu_init(layout, None, effects)),
        );

        register_online_layout_init!(self, "WOLLadderScreenInit", cb::wol_ladder_screen_init);
        register_online_layout_init!(self, "WOLLoginMenuInit", cb::wol_login_menu_init);
        register_online_layout_init!(self, "WOLLocaleSelectInit", cb::wol_locale_select_init);
        self.register_layout_init("WOLLobbyMenuInit", |layout, effects| {
            cb::wol_lobby_menu_init(layout, None, effects)
        });
        register_online_layout_init!(self, "WOLGameSetupMenuInit", cb::wol_game_setup_menu_init);
        register_online_layout_init!(self, "WOLMapSelectMenuInit", cb::wol_map_select_menu_init);
        register_online_layout_init!(self, "WOLBuddyOverlayInit", cb::wol_buddy_overlay_init);
        register_online_layout_init!(
            self,
            "WOLBuddyOverlayRCMenuInit",
            cb::wol_buddy_overlay_rc_menu_init
        );
        register_online_layout_init!(self, "RCGameDetailsMenuInit", cb::rc_game_details_menu_init);
        register_online_layout_init!(
            self,
            "GameSpyPlayerInfoOverlayInit",
            cb::popup_player_info_init
        );
        register_online_layout_init!(self, "WOLMessageWindowInit", cb::wol_message_window_init);
        register_online_layout_init!(self, "WOLQuickMatchMenuInit", cb::wol_quick_match_menu_init);
        register_online_layout_init!(self, "WOLWelcomeMenuInit", cb::wol_welcome_menu_init);
        register_online_layout_init!(self, "WOLStatusMenuInit", cb::wol_status_menu_init);
        register_online_layout_init!(self, "WOLQMScoreScreenInit", cb::wol_qm_score_screen_init);
        register_online_layout_init!(
            self,
            "WOLCustomScoreScreenInit",
            cb::wol_custom_score_screen_init
        );
        #[cfg(feature = "online_ui")]
        self.layout_init.insert(
            "NetworkDirectConnectInit".into(),
            Box::new(|layout, effects| cb::network_direct_connect_init(layout, None, effects)),
        );
        register_online_layout_init!(self, "PopupHostGameInit", cb::popup_host_game_init);
        register_online_layout_init!(self, "PopupJoinGameInit", cb::popup_join_game_init);
        register_online_layout_init!(self, "PopupLadderSelectInit", cb::popup_ladder_select_init);

        self.register_layout_init("InGamePopupMessageInit", |layout, effects| {
            cb::in_game_popup_message_init(layout, None, effects)
        });
        self.register_layout_init("GameInfoWindowInit", |layout, effects| {
            effects
                .with_manager(|manager, effects| cb::game_info_window_init(layout, None, manager, effects.window_manager_owner))
        });
        self.layout_init.insert(
            "ScoreScreenInit".into(),
            Box::new(|layout, effects| cb::score_screen_init(layout, None, effects)),
        );
        self.register_layout_init("DownloadMenuInit", |layout, effects| {
            effects.with_manager(|manager, effects| cb::download_menu_init(layout, None, manager, effects))
        });
        self.layout_init.insert(
            "DifficultySelectInit".into(),
            Box::new(|layout, effects| cb::difficulty_select_init(layout, None, effects)),
        );
        self.register_layout_init("PopupReplayInit", |layout, effects| {
            effects.with_manager(|manager, effects| {
                cb::popup_replay_init(layout, None, manager, effects)
            })
        });
    }

    fn populate_layout_update_table(&mut self) {
        self.layout_update.insert(
            "MainMenuUpdate".into(),
            Box::new(|layout, effects| {
                if let Err(err) =
                    effects.with_main_menu(|menu, effects| menu.update(layout, None, effects))
                {
                    log::warn!("MainMenuUpdate failed: {}", err);
                }
            }),
        );
        self.register_layout_update("OptionsMenuUpdate", options_menu_update);
        self.layout_update.insert(
            "SinglePlayerMenuUpdate".into(),
            Box::new(|layout, effects| {
                let _ = effects.with_single_player_menu(|menu, effects| {
                    menu.update_with_effects(layout, None, effects)
                });
            }),
        );
        self.layout_update.insert(
            "MapSelectMenuUpdate".into(),
            Box::new(|layout, effects| {
                let _ = effects.with_map_select_menu(|menu, effects| {
                    menu.update_with_effects(layout, None, effects)
                });
            }),
        );
        self.register_layout_update("LanLobbyMenuUpdate", lan_lobby_menu_update);
        self.register_layout_update("ReplayMenuUpdate", |layout, effects| {
            cb::replay_menu_update(layout, None, effects)
        });
        self.register_layout_update("SaveLoadMenuUpdate", |layout, effects| {
            cb::save_load_menu_update(layout, None, effects)
        });
        self.register_layout_update("CreditsMenuUpdate", credits_menu_update);
        self.register_layout_update("LanGameOptionsMenuUpdate", |layout, effects| {
            cb::lan_game_options_menu_update(layout, None, effects)
        });
        self.register_layout_update("LanMapSelectMenuUpdate", |layout, effects| {
            cb::lan_map_select_menu_update(layout, None)
        });
        self.register_layout_update("SkirmishGameOptionsMenuUpdate", |layout, effects| {
            cb::skirmish_game_options_menu_update(layout, None, effects)
        });
        self.register_layout_update("SkirmishMapSelectMenuUpdate", |layout, effects| {
            cb::skirmish_map_select_menu_update(layout, None)
        });
        self.layout_update.insert(
            "ChallengeMenuUpdate".into(),
            Box::new(|layout, effects| cb::challenge_menu_update(layout, None, effects)),
        );

        register_online_layout_update!(self, "WOLLadderScreenUpdate", cb::wol_ladder_screen_update);
        register_online_layout_update!(self, "WOLLoginMenuUpdate", cb::wol_login_menu_update);
        register_online_layout_update!(self, "WOLLocaleSelectUpdate", cb::wol_locale_select_update);
        register_online_layout_update!(self, "WOLLobbyMenuUpdate", cb::wol_lobby_menu_update);
        register_online_layout_update!(
            self,
            "WOLGameSetupMenuUpdate",
            cb::wol_game_setup_menu_update
        );
        register_online_layout_update!(self, "PopupHostGameUpdate", cb::popup_host_game_update);
        register_online_layout_update!(
            self,
            "WOLMapSelectMenuUpdate",
            cb::wol_map_select_menu_update
        );
        register_online_layout_update!(self, "WOLBuddyOverlayUpdate", cb::wol_buddy_overlay_update);
        register_online_layout_update!(
            self,
            "GameSpyPlayerInfoOverlayUpdate",
            cb::popup_player_info_update
        );
        register_online_layout_update!(
            self,
            "WOLMessageWindowUpdate",
            cb::wol_message_window_update
        );
        register_online_layout_update!(
            self,
            "WOLQuickMatchMenuUpdate",
            cb::wol_quick_match_menu_update
        );
        register_online_layout_update!(self, "WOLWelcomeMenuUpdate", cb::wol_welcome_menu_update);
        register_online_layout_update!(self, "WOLStatusMenuUpdate", cb::wol_status_menu_update);
        register_online_layout_update!(
            self,
            "WOLQMScoreScreenUpdate",
            cb::wol_qm_score_screen_update
        );
        register_online_layout_update!(
            self,
            "WOLCustomScoreScreenUpdate",
            cb::wol_custom_score_screen_update
        );
        register_online_layout_update!(
            self,
            "NetworkDirectConnectUpdate",
            cb::network_direct_connect_update
        );

        self.layout_update.insert(
            "ScoreScreenUpdate".into(),
            Box::new(|layout, effects| cb::score_screen_update(layout, None, effects)),
        );
        self.register_layout_update("DownloadMenuUpdate", |layout, effects| {
            effects.with_manager(|manager, effects| {
                cb::download_menu_update(layout, None, manager, effects)
            })
        });
        self.register_layout_update("PopupReplayUpdate", |layout, effects| {
            effects.with_manager(|manager, effects| {
                cb::popup_replay_update(layout, None, manager, effects)
            })
        });
    }

    fn populate_layout_shutdown_table(&mut self) {
        self.layout_shutdown.insert(
            "MainMenuShutdown".into(),
            Box::new(|layout, data, effects| {
                if let Err(err) =
                    effects.with_main_menu(|menu, effects| menu.shutdown(layout, data, effects))
                {
                    log::warn!("MainMenuShutdown failed: {}", err);
                }
            }),
        );
        self.register_layout_shutdown_without_data("OptionsMenuShutdown", options_menu_shutdown);
        self.register_layout_shutdown_without_data("SaveLoadMenuShutdown", |layout, effects| {
            cb::save_load_menu_shutdown(layout, None, effects)
        });
        self.register_layout_shutdown_without_data(
            "PopupCommunicatorShutdown",
            |layout, effects| cb::popup_communicator_shutdown(layout, None),
        );
        self.register_layout_shutdown_without_data(
            "KeyboardOptionsMenuShutdown",
            |layout, effects| cb::keyboard_options_menu_shutdown(layout, None, effects),
        );
        self.register_layout_shutdown_without_data(
            "SinglePlayerMenuShutdown",
            single_player_menu_shutdown,
        );
        self.register_layout_shutdown_without_data(
            "MapSelectMenuShutdown",
            map_select_menu_shutdown,
        );
        self.register_layout_shutdown_without_data("LanLobbyMenuShutdown", lan_lobby_menu_shutdown);
        self.register_layout_shutdown_without_data("ReplayMenuShutdown", |layout, effects| {
            cb::replay_menu_shutdown(layout, None, effects)
        });
        self.layout_shutdown.insert(
            "CreditsMenuShutdown".into(),
            Box::new(|layout, _, effects| {
                if let Err(error) = effects.with_credits_menu(|menu, effects| {
                    menu.shutdown_with_effects(layout, None, effects)
                }) {
                    log::warn!("CreditsMenuShutdown failed: {error}");
                }
            }),
        );
        self.register_layout_shutdown_without_data(
            "LanGameOptionsMenuShutdown",
            |layout, effects| cb::lan_game_options_menu_shutdown(layout, None, effects),
        );
        self.register_layout_shutdown_without_data(
            "LanMapSelectMenuShutdown",
            |layout, effects| cb::lan_map_select_menu_shutdown(layout, None, effects),
        );
        self.register_layout_shutdown_without_data(
            "SkirmishGameOptionsMenuShutdown",
            |layout, effects| cb::skirmish_game_options_menu_shutdown(layout, None, effects),
        );
        self.register_layout_shutdown_without_data(
            "SkirmishMapSelectMenuShutdown",
            |layout, effects| cb::skirmish_map_select_menu_shutdown(layout, None, effects),
        );
        self.layout_shutdown.insert(
            "ChallengeMenuShutdown".into(),
            Box::new(|layout, data, effects| cb::challenge_menu_shutdown(layout, data, effects)),
        );

        register_online_layout_shutdown!(
            self,
            "WOLLadderScreenShutdown",
            cb::wol_ladder_screen_shutdown
        );
        register_online_layout_shutdown!(self, "WOLLoginMenuShutdown", cb::wol_login_menu_shutdown);
        register_online_layout_shutdown!(
            self,
            "WOLLocaleSelectShutdown",
            cb::wol_locale_select_shutdown
        );
        self.register_layout_shutdown_without_data("WOLLobbyMenuShutdown", |layout, effects| {
            cb::wol_lobby_menu_shutdown(layout, None, effects)
        });
        register_online_layout_shutdown!(
            self,
            "WOLGameSetupMenuShutdown",
            cb::wol_game_setup_menu_shutdown
        );
        register_online_layout_shutdown!(
            self,
            "WOLMapSelectMenuShutdown",
            cb::wol_map_select_menu_shutdown
        );
        register_online_layout_shutdown!(
            self,
            "WOLBuddyOverlayShutdown",
            cb::wol_buddy_overlay_shutdown
        );
        register_online_layout_shutdown!(
            self,
            "GameSpyPlayerInfoOverlayShutdown",
            cb::popup_player_info_shutdown
        );
        register_online_layout_shutdown!(
            self,
            "WOLMessageWindowShutdown",
            cb::wol_message_window_shutdown
        );
        register_online_layout_shutdown!(
            self,
            "WOLQuickMatchMenuShutdown",
            cb::wol_quick_match_menu_shutdown
        );
        register_online_layout_shutdown!(
            self,
            "WOLWelcomeMenuShutdown",
            cb::wol_welcome_menu_shutdown
        );
        register_online_layout_shutdown!(
            self,
            "WOLStatusMenuShutdown",
            cb::wol_status_menu_shutdown
        );
        register_online_layout_shutdown!(
            self,
            "WOLQMScoreScreenShutdown",
            cb::wol_qm_score_screen_shutdown
        );
        register_online_layout_shutdown!(
            self,
            "WOLCustomScoreScreenShutdown",
            cb::wol_custom_score_screen_shutdown
        );
        register_online_layout_shutdown!(
            self,
            "NetworkDirectConnectShutdown",
            cb::network_direct_connect_shutdown
        );

        self.register_layout_shutdown_without_data("ScoreScreenShutdown", |layout, effects| {
            cb::score_screen_shutdown(layout, None, effects)
        });
        self.register_layout_shutdown_without_data("DownloadMenuShutdown", |layout, effects| {
            cb::download_menu_shutdown(layout, None, effects.window_manager_owner)
        });
        self.register_layout_shutdown_without_data("PopupReplayShutdown", |layout, effects| {
            cb::popup_replay_shutdown(layout, None, effects)
        });
    }
}

impl Default for ScriptCallbackRegistry {
    fn default() -> Self {
        Self::new()
    }
}
