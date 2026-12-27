//! Resolve callbacks attached to one WND control.

use super::*;
use crate::helpers::TheControlBar;

pub(super) fn bind_system(manager: &WindowManager, window: &mut GameWindow, name: &str) {
    match name {
        "GameWinDefaultSystem"
        | "GadgetCheckBoxSystem"
        | "GadgetComboBoxSystem"
        | "GadgetHorizontalSliderSystem"
        | "GadgetListBoxSystem"
        | "GadgetProgressBarSystem"
        | "GadgetPushButtonSystem"
        | "GadgetRadioButtonSystem"
        | "GadgetStaticTextSystem"
        | "GadgetTabControlSystem"
        | "GadgetTextEntrySystem"
        | "GadgetVerticalSliderSystem"
        | "MOTDSystem" => {
            window.set_system_callback(default_system_callback);
        }
        "ControlBarSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                crate::gui::callbacks::control_bar_callbacks::receiving_control_bar_system(
                    window, msg, data1, data2, effects,
                )
            });
            window.mark_control_bar_system_callback();
        }
        "ControlBarObserverSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                crate::gui::control_bar::control_bar_observer::control_bar_observer_system(
                    window, msg, data1, data2, effects,
                )
            });
            window.mark_control_bar_observer_system_callback();
        }
        "DiplomacySystem" => {
            window.set_system_callback_with_message_sink(
                crate::gui::callbacks::diplomacy::diplomacy_system_receiving,
            );
        }
        "InGameChatSystem" => {
            window.set_system_callback_with_message_sink(
                crate::gui::callbacks::ingame_callbacks::in_game_chat_system_receiving,
            );
        }

        "ReplayControlSystem" => {
            window.set_system_callback_with_message_sink(
                crate::gui::callbacks::ingame_callbacks::replay_control_system_receiving,
            );
        }

        "IdleWorkerSystem" => {
            window.set_system_callback_with_message_sink(
                crate::gui::callbacks::ingame_callbacks::idle_worker_system_receiving,
            );
        }

        "MessageBoxSystem" => {
            window.set_system_callback_with_message_sink(
                crate::gui::callbacks::message_box::message_box_system_receiving,
            );
        }
        "ExtendedMessageBoxSystem" => {
            window.set_system_callback_with_message_sink(
                crate::gui::callbacks::message_box::extended_message_box_system_receiving,
            );
        }
        "EstablishConnectionsControlSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                if !matches!(msg, WindowMessage::GadgetSelected) {
                    return WindowMsgHandled::Ignored;
                }
                effects.with_establish_connections_menu(|menu, effects| {
                    menu.system(window, msg, data1, data2, effects)
                })
            });
        }
        "DisconnectControlSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                if !matches!(
                    msg,
                    WindowMessage::GadgetSelected | WindowMessage::GadgetEditDone
                ) {
                    return WindowMsgHandled::Ignored;
                }
                effects.with_disconnect_menu(|menu, effects| {
                    menu.system(window, msg, data1, data2, effects)
                })
            });
        }
        "MainMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                let raw_msg = map_window_message_to_main_menu(msg);
                if raw_msg == 0 {
                    return WindowMsgHandled::Ignored;
                }
                if effects.with_main_menu_for_window(window, |menu, effects, window| {
                    menu.system_for_window(window, raw_msg, data1, data2, effects)
                }) {
                    WindowMsgHandled::Handled
                } else {
                    WindowMsgHandled::Ignored
                }
            });
            window.mark_main_menu_system_callback();
        }
        "SinglePlayerMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                effects.with_single_player_menu(|menu, effects| {
                    menu.system_with_effects(window, msg, data1, data2, effects)
                })
            });
        }
        "OptionsMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                effects.with_options_menu(|menu, effects| {
                    menu.system_with_effects(window, msg, data1, data2, effects)
                })
            });
            window.mark_options_menu_system_callback();
        }
        "MapSelectMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                effects.with_map_select_menu(|menu, effects| {
                    menu.system_with_effects(window, msg, data1, data2, effects)
                })
            });
        }
        "CreditsMenuSystem" => {
            window.set_system_callback(|window, msg, d1, d2| {
                crate::gui::callbacks::owned_credits_menu::system(window, msg, d1, d2)
            });
        }
        "LanLobbyMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                effects.with_lan_lobby_menu(|menu, effects| {
                    menu.system(window, msg, data1, data2, effects)
                })
            });
        }
        "QuitMessageBoxSystem" => {
            window.set_system_callback_with_message_sink(
                crate::gui::callbacks::message_box::quit_message_box_system_receiving,
            );
        }
        "GeneralsExpPointsSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                if msg == WindowMessage::GadgetSelected {
                    let input_provenance = effects.input_provenance();
                    let control_id = data1 as u32;
                    let button_exit_id =
                        NameKeyGenerator::name_to_key("GeneralsExpPoints.wnd:ButtonExit");
                    if control_id == button_exit_id {
                        TheControlBar::hide_purchase_science(effects.ui_mut());
                    } else if let Some(clicks) = effects.pending_control_bar_clicks.as_deref_mut() {
                        const GBM_SELECTED: u32 = 16384 + 8;
                        clicks.push(crate::helpers::LiveControlBarClick::from_input(
                            control_id,
                            GBM_SELECTED,
                            input_provenance,
                        ));
                    }
                    return WindowMsgHandled::Handled;
                }
                generals_exp_points_system(window, msg, data1, data2, effects)
            });
        }
        "IMECandidateWindowSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                ime_candidate_window_system(window, msg, data1, data2)
            });
        }
        "InGamePopupMessageSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                in_game_popup_message_system_with_sink(window, msg, data1, data2, effects)
            });
        }
        "PopupCommunicatorSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                effects.with_manager(|manager, effects| {
                    popup_communicator_system(window, msg, data1, data2, manager, effects)
                })
            });
        }
        "PopupJoinGameSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                popup_join_game_system(window, msg, data1, data2)
            });
        }
        "PopupHostGameSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                popup_host_game_system(window, msg, data1, data2)
            });
        }
        "PopupLadderSelectSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                popup_ladder_select_system(window, msg, data1, data2)
            });
        }
        "RCGameDetailsMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                rc_game_details_menu_system(window, msg, data1, data2)
            });
        }
        "DownloadMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                download_menu_system(window, msg, data1, data2, effects)
            });
        }
        "QuitMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                quit_menu_system(window, msg, data1, data2, effects)
            });
            window.mark_quit_menu_system_callback();
        }
        "SaveLoadMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                save_load_menu_system(window, msg, data1, data2, effects)
            });
        }
        "PopupReplaySystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                effects.with_manager(|manager, effects| {
                    popup_replay_system(window, msg, data1, data2, manager, effects)
                })
            });
        }
        "ReplayMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                replay_menu_system(window, msg, data1, data2, effects)
            });
            window.mark_replay_menu_system_callback();
            if let Some(state) = manager.replay_menu.as_ref() {
                window.set_user_data(state.clone());
            }
        }
        "ChallengeMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                challenge_menu_system(window, msg, data1, data2, effects)
            });
        }
        "DifficultySelectSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                difficulty_select_system(window, msg, data1, data2, effects)
            });
        }
        "KeyboardOptionsMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                keyboard_options_menu_system(window, msg, data1, data2, effects)
            });
        }
        "GameSpyPlayerInfoOverlaySystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                popup_player_info_system(window, msg, data1, data2)
            });
        }
        "ScoreScreenSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                score_screen_system(window, msg, data1, data2, effects)
            });
        }
        "SkirmishMapSelectMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                effects.with_manager(|manager, effects| {
                    skirmish_map_select_menu_system(window, msg, data1, data2, manager, effects)
                })
            });
        }
        "SkirmishGameOptionsMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                skirmish_game_options_menu_system(window, msg, data1, data2, effects)
            });
        }
        "LanMapSelectMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                effects.with_manager(|manager, effects| {
                    lan_map_select_menu_system(window, msg, data1, data2, manager, effects)
                })
            });
        }
        "LanGameOptionsMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                lan_game_options_menu_system(window, msg, data1, data2, effects)
            });
        }
        "GameInfoWindowSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                game_info_window_system(window, msg, data1, data2)
            });
        }
        "NetworkDirectConnectSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                network_direct_connect_system(window, msg, data1, data2)
            });
        }
        "WOLLoginMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_login_menu_system(window, msg, data1, data2)
            });
        }
        "WOLLocaleSelectSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_locale_select_system(window, msg, data1, data2)
            });
        }
        "WOLMessageWindowSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_message_window_system(window, msg, data1, data2)
            });
        }
        "WOLBuddyOverlaySystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_buddy_overlay_system(window, msg, data1, data2)
            });
        }
        "WOLBuddyOverlayRCMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_buddy_overlay_rc_menu_system(window, msg, data1, data2)
            });
        }
        "PopupBuddyNotificationSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                popup_buddy_notification_system(window, msg, data1, data2)
            });
        }
        "WOLStatusMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_status_menu_system(window, msg, data1, data2)
            });
        }
        "WOLWelcomeMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_welcome_menu_system(window, msg, data1, data2)
            });
        }
        "WOLLobbyMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_lobby_menu_system(window, msg, data1, data2)
            });
        }
        "WOLLadderScreenSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_ladder_screen_system(window, msg, data1, data2)
            });
        }
        "WOLMapSelectMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_map_select_menu_system(window, msg, data1, data2)
            });
        }
        "WOLGameSetupMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_game_setup_menu_system(window, msg, data1, data2)
            });
        }
        "WOLQuickMatchMenuSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_quick_match_menu_system(window, msg, data1, data2)
            });
        }
        "WOLQMScoreScreenSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_qm_score_screen_system(window, msg, data1, data2)
            });
        }
        "WOLCustomScoreScreenSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_custom_score_screen_system(window, msg, data1, data2)
            });
        }
        "PassMessagesToParentSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                if msg == WindowMessage::Create
                    || msg == WindowMessage::Destroy
                    || msg == WindowMessage::ScriptCreate
                {
                    return WindowMsgHandled::Ignored;
                }

                if let Some(parent) = window.get_parent() {
                    effects.with_lent_window(window, |effects| {
                        parent
                            .borrow_mut()
                            .send_system_message(msg, data1, data2, effects)
                    })
                } else {
                    WindowMsgHandled::Ignored
                }
            });
            window.mark_parent_forwarding_callback();
        }
        "PassSelectedButtonsToParentSystem" => {
            window.set_system_callback_with_message_sink(|window, msg, data1, data2, effects| {
                if msg != WindowMessage::GadgetSelected
                    && msg != WindowMessage::GadgetRightClick
                    && msg != WindowMessage::GadgetMouseEntering
                    && msg != WindowMessage::GadgetMouseLeaving
                    && msg != WindowMessage::GadgetEditDone
                {
                    return WindowMsgHandled::Ignored;
                }

                if let Some(parent) = window.get_parent() {
                    effects.with_lent_window(window, |effects| {
                        parent
                            .borrow_mut()
                            .send_system_message(msg, data1, data2, effects)
                    })
                } else {
                    WindowMsgHandled::Ignored
                }
            });
            window.mark_button_forwarding_callback();
        }
        other => {
            warn!("Unimplemented system callback '{}', using default.", other);
            window.set_system_callback(default_system_callback);
        }
    }
}

pub(super) fn bind_input(window: &mut GameWindow, name: &str) {
    match name {
        "BeaconWindowInput" => {
            window.set_input_callback_with_message_sink(beacon_window_input);
        }
        "GameWinDefaultInput"
        | "DisconnectControlInput"
        | "EstablishConnectionsControlInput"
        | "GadgetCheckBoxInput"
        | "GadgetComboBoxInput"
        | "GadgetHorizontalSliderInput"
        | "GadgetListBoxInput"
        | "GadgetListBoxMultiInput"
        | "GadgetPushButtonInput"
        | "GadgetRadioButtonInput"
        | "GadgetStaticTextInput"
        | "GadgetTabControlInput"
        | "GadgetTextEntryInput"
        | "GadgetVerticalSliderInput" => {
            window.set_input_callback_with_message_sink(|window, msg, d1, d2, _effects| {
                default_input_callback(window, msg, d1, d2)
            });
        }
        "GameWinBlockInput" => {
            window.set_input_callback(|_window, msg, _data1, _data2| match msg {
                WindowMessage::Char | WindowMessage::MousePos => WindowMsgHandled::Ignored,
                _ => WindowMsgHandled::Handled,
            });
        }
        "ControlBarInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                crate::gui::callbacks::control_bar_callbacks::receiving_control_bar_system(
                    window, msg, data1, data2, effects,
                )
            });
        }
        "LeftHUDInput" => {
            window.set_input_callback_with_message_sink(
                crate::gui::callbacks::control_bar_callbacks::left_hud_input,
            );
        }
        "DiplomacyInput" => {
            window.set_input_callback_with_message_sink(
                crate::gui::callbacks::diplomacy::diplomacy_input_receiving,
            );
        }
        "InGameChatInput" => {
            window.set_input_callback_with_message_sink(
                crate::gui::callbacks::ingame_callbacks::in_game_chat_input_receiving,
            );
        }

        "ReplayControlInput" => {
            window.set_input_callback_with_message_sink(
                crate::gui::callbacks::ingame_callbacks::replay_control_input_receiving,
            );
        }

        "MainMenuInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                let raw_msg = map_window_message_to_main_menu(msg);
                if raw_msg == 0 {
                    return WindowMsgHandled::Ignored;
                }
                if effects.with_main_menu_for_window(window, |menu, effects, window| {
                    menu.input_for_window(window, raw_msg, data1, data2, effects)
                }) {
                    WindowMsgHandled::Handled
                } else {
                    WindowMsgHandled::Ignored
                }
            });
        }
        "SinglePlayerMenuInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                effects.with_single_player_menu(|menu, effects| {
                    menu.input_with_effects(window, msg, data1, data2, effects)
                })
            });
        }
        "OptionsMenuInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                effects.with_options_menu(|menu, effects| {
                    menu.input(window, msg, data1, data2, effects)
                })
            });
        }
        "MapSelectMenuInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                effects.with_map_select_menu(|menu, effects| {
                    menu.input_with_effects(window, msg, data1, data2, effects)
                })
            });
        }
        "CreditsMenuInput" => {
            window.set_input_callback_with_message_sink(|window, msg, d1, d2, effects| {
                crate::gui::callbacks::owned_credits_menu::input(window, msg, d1, d2, effects)
            });
        }
        "LanLobbyMenuInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                effects.with_lan_lobby_menu(|menu, effects| {
                    menu.input(window, msg, data1, data2, effects)
                })
            });
        }
        "GeneralsExpPointsInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                generals_exp_points_input(window, msg, data1, data2, effects)
            });
        }
        "IMECandidateWindowInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                ime_candidate_window_input(window, msg, data1, data2)
            });
        }
        "InGamePopupMessageInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                in_game_popup_message_input(window, msg, data1, data2, effects)
            });
        }
        "PopupCommunicatorInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                effects.with_manager(|manager, effects| {
                    popup_communicator_input(window, msg, data1, data2, manager, effects)
                })
            });
        }
        "PopupJoinGameInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                popup_join_game_input(window, msg, data1, data2)
            });
        }
        "PopupHostGameInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                popup_host_game_input(window, msg, data1, data2)
            });
        }
        "PopupLadderSelectInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                popup_ladder_select_input(window, msg, data1, data2)
            });
        }
        "DownloadMenuInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                download_menu_input(window, msg, data1, data2, effects)
            });
        }
        "SaveLoadMenuInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                save_load_menu_input(window, msg, data1, data2, effects)
            });
        }
        "PopupReplayInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                popup_replay_input(window, msg, data1, data2, effects)
            });
        }
        "ReplayMenuInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                replay_menu_input(window, msg, data1, data2, effects)
            });
        }
        "ChallengeMenuInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                challenge_menu_input(window, msg, data1, data2, effects)
            });
        }
        "DifficultySelectInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                difficulty_select_input(window, msg, data1, data2, effects)
            });
        }
        "KeyboardOptionsMenuInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                keyboard_options_menu_input(window, msg, data1, data2, effects)
            });
        }
        "GameSpyPlayerInfoOverlayInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                popup_player_info_input(window, msg, data1, data2)
            });
        }
        "ScoreScreenInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                score_screen_input(window, msg, data1, data2, effects)
            });
        }
        "SkirmishMapSelectMenuInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                skirmish_map_select_menu_input(window, msg, data1, data2, effects)
            });
        }
        "SkirmishGameOptionsMenuInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                skirmish_game_options_menu_input(window, msg, data1, data2, effects)
            });
        }
        "LanMapSelectMenuInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                lan_map_select_menu_input(window, msg, data1, data2, effects)
            });
        }
        "LanGameOptionsMenuInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                lan_game_options_menu_input(window, msg, data1, data2, effects)
            });
        }
        "NetworkDirectConnectInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                network_direct_connect_input(window, msg, data1, data2)
            });
        }
        "WOLLoginMenuInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_login_menu_input(window, msg, data1, data2)
            });
        }
        "WOLLocaleSelectInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_locale_select_input(window, msg, data1, data2)
            });
        }
        "WOLMessageWindowInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_message_window_input(window, msg, data1, data2)
            });
        }
        "WOLBuddyOverlayInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_buddy_overlay_input(window, msg, data1, data2)
            });
        }
        "WOLStatusMenuInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_status_menu_input(window, msg, data1, data2)
            });
        }
        "WOLWelcomeMenuInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_welcome_menu_input(window, msg, data1, data2)
            });
        }
        "WOLLobbyMenuInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_lobby_menu_input(window, msg, data1, data2)
            });
        }
        "WOLLadderScreenInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_ladder_screen_input(window, msg, data1, data2)
            });
        }
        "WOLMapSelectMenuInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_map_select_menu_input(window, msg, data1, data2)
            });
        }
        "WOLGameSetupMenuInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_game_setup_menu_input(window, msg, data1, data2)
            });
        }
        "WOLQuickMatchMenuInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_quick_match_menu_input(window, msg, data1, data2)
            });
        }
        "WOLQMScoreScreenInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_qm_score_screen_input(window, msg, data1, data2)
            });
        }
        "WOLCustomScoreScreenInput" => {
            window.set_input_callback_with_message_sink(|window, msg, data1, data2, effects| {
                wol_custom_score_screen_input(window, msg, data1, data2)
            });
        }
        other => {
            warn!("Unimplemented input callback '{}', using default.", other);
            window.set_input_callback_with_message_sink(|window, msg, d1, d2, _effects| {
                default_input_callback(window, msg, d1, d2)
            });
        }
    }
}

pub(super) fn bind_draw(window: &mut GameWindow, name: &str) {
    match name {
        "GameWinDefaultDraw" => {
            // C++ FunctionLexicon: GameWinDefaultDraw is a no-op.
            window.set_draw_callback(legacy_default_draw_callback);
        }
        "W3DGameWinDefaultDraw" => {
            window.set_draw_callback(default_draw_callback);
        }
        "W3DGadgetPushButtonDraw" => {
            window.set_draw_callback(w3d_gadget_push_button_draw);
        }
        "W3DGadgetPushButtonImageDraw" => {
            window.set_draw_callback(w3d_gadget_push_button_image_draw);
        }
        "W3DGadgetStaticTextDraw" => {
            window.set_draw_callback(w3d_gadget_static_text_draw);
        }
        "W3DGadgetStaticTextImageDraw" => {
            window.set_draw_callback(w3d_gadget_static_text_image_draw);
        }
        "W3DGadgetProgressBarDraw" => {
            window.set_draw_callback(w3d_gadget_progress_bar_draw);
        }
        "W3DGadgetProgressBarImageDraw" => {
            window.set_draw_callback(w3d_gadget_progress_bar_image_draw);
        }
        "W3DGadgetProgressBarImageDrawA" => {
            window.set_draw_callback(w3d_gadget_progress_bar_image_draw_a);
        }
        "W3DGadgetCheckBoxDraw" => {
            window.set_draw_callback(w3d_gadget_check_box_draw);
        }
        "W3DGadgetCheckBoxImageDraw" => {
            window.set_draw_callback(w3d_gadget_check_box_image_draw);
        }
        "W3DGadgetRadioButtonDraw" => {
            window.set_draw_callback(w3d_gadget_radio_button_draw);
        }
        "W3DGadgetRadioButtonImageDraw" => {
            window.set_draw_callback(w3d_gadget_radio_button_image_draw);
        }
        "W3DGadgetHorizontalSliderDraw" => {
            window.set_draw_callback(w3d_gadget_horizontal_slider_draw);
        }
        "W3DGadgetHorizontalSliderImageDraw" => {
            window.set_draw_callback(w3d_gadget_horizontal_slider_image_draw);
        }
        "W3DGadgetHorizontalSliderImageDrawA" => {
            window.set_draw_callback(w3d_gadget_horizontal_slider_image_draw_a);
        }
        "W3DGadgetHorizontalSliderImageDrawB" => {
            window.set_draw_callback(w3d_gadget_horizontal_slider_image_draw_b);
        }
        "W3DGadgetVerticalSliderDraw" => {
            window.set_draw_callback(w3d_gadget_vertical_slider_draw);
        }
        "W3DGadgetVerticalSliderImageDraw" => {
            window.set_draw_callback(w3d_gadget_vertical_slider_image_draw);
        }
        "W3DGadgetTextEntryDraw" => {
            window.set_draw_callback(w3d_gadget_text_entry_draw);
        }
        "W3DGadgetTextEntryImageDraw" => {
            window.set_draw_callback(w3d_gadget_text_entry_image_draw);
        }
        "W3DGadgetListBoxDraw" => {
            window.set_draw_callback(w3d_gadget_list_box_draw);
        }
        "W3DGadgetListBoxImageDraw" => {
            window.set_draw_callback(w3d_gadget_list_box_image_draw);
        }
        "W3DGadgetTabControlDraw" => {
            window.set_draw_callback(w3d_gadget_tab_control_draw);
        }
        "W3DGadgetTabControlImageDraw" => {
            window.set_draw_callback(w3d_gadget_tab_control_image_draw);
        }
        "W3DGadgetComboBoxDraw" => {
            window.set_draw_callback(w3d_gadget_combo_box_draw);
        }
        "W3DGadgetComboBoxImageDraw" => {
            window.set_draw_callback(w3d_gadget_combo_box_image_draw);
        }
        "W3DMainMenuDraw" => {
            window.set_draw_callback(w3d_main_menu_draw);
        }
        "W3DMainMenuFourDraw" => {
            window.set_draw_callback(w3d_main_menu_four_draw);
        }
        "W3DMetalBarMenuDraw" => {
            window.set_draw_callback(w3d_metal_bar_menu_draw);
        }
        "W3DCreditsMenuDraw" => {
            window.set_draw_callback(w3d_credits_menu_draw);
        }
        "W3DShellMenuSchemeDraw" => {
            window.set_draw_callback(w3d_shell_menu_scheme_draw);
        }
        "W3DClockDraw" => {
            window.set_draw_callback(w3d_clock_draw);
        }
        "W3DMainMenuMapBorder" => {
            window.set_draw_callback(w3d_main_menu_map_border);
        }
        "W3DMainMenuButtonDropShadowDraw" => {
            window.set_draw_callback(w3d_main_menu_button_drop_shadow_draw);
        }
        "W3DMainMenuRandomTextDraw" => {
            window.set_draw_callback(w3d_main_menu_random_text_draw);
        }
        "W3DThinBorderDraw" => {
            window.set_draw_callback(w3d_thin_border_draw);
        }
        "W3DCameoMovieDraw" => {
            window.set_draw_callback(w3d_cameo_movie_draw);
        }
        "W3DLeftHUDDraw" => {
            window.set_radar_draw_callback();
        }
        "W3DRightHUDDraw" => {
            window.set_draw_callback(w3d_right_hud_draw);
        }
        "W3DPowerDraw" => {
            window.set_draw_callback(w3d_power_draw);
        }
        "W3DPowerDrawA" => {
            window.set_draw_callback(w3d_power_draw_a);
        }
        "W3DCommandBarTopDraw" => {
            window.set_draw_callback(w3d_command_bar_top_draw);
        }
        "W3DCommandBarBackgroundDraw" => {
            window.set_draw_callback(w3d_command_bar_background_draw);
        }
        "W3DCommandBarForegroundDraw" => {
            window.set_draw_callback(w3d_command_bar_foreground_draw);
        }
        "W3DCommandBarGridDraw" => {
            window.set_draw_callback(w3d_command_bar_grid_draw);
        }
        "W3DCommandBarGenExpDraw" => {
            window.set_draw_callback(w3d_command_bar_gen_exp_draw);
        }
        "W3DCommandBarHelpPopupDraw" => {
            window.set_draw_callback(w3d_command_bar_help_popup_draw);
        }
        "W3DNoDraw" => {
            window.set_draw_callback(w3d_no_draw);
        }
        "W3DDrawMapPreview" => {
            window.set_draw_callback(w3d_draw_map_preview);
        }
        "IMECandidateMainDraw" => {
            window.set_draw_callback(ime_candidate_main_draw);
        }
        "IMECandidateTextAreaDraw" => {
            window.set_draw_callback(|window, inst, draw_context| {
                ime_candidate_text_area_draw(window, inst, draw_context)
            });
        }
        other => {
            warn!("Unimplemented draw callback '{}', using default.", other);
            window.set_draw_callback(default_draw_callback);
        }
    }
}
