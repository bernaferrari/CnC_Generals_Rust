//! Resolve callbacks for the layout's lifecycle.

use super::*;

pub(super) fn bind_init(layout: &mut WindowLayout, name: &str) {
    layout.init_callback = match name {
        "W3DMainMenuInit" | "MainMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, _, effects| {
                effects.with_manager(|manager, effects| {
                    apply_w3d_main_menu_runtime_draw_overrides(manager)
                });
                if let Err(err) =
                    effects.with_main_menu(|menu, effects| menu.init(layout, None, effects))
                {
                    warn!("Main menu init failed: {}", err);
                }
            }));
            None
        }
        "SinglePlayerMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, _, effects| {
                if let Err(err) = effects.with_single_player_menu(|menu, effects| {
                    menu.init_with_effects(layout, None, effects)
                }) {
                    warn!("Single player menu init failed: {}", err);
                }
            }));
            None
        }
        "OptionsMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                let camera = data.and_then(|data| {
                    data.downcast_ref::<crate::gui::callbacks::OptionsCameraInputObservation>()
                });
                if let Err(err) = effects.with_options_menu(|menu, effects| {
                    menu.init_with_camera_input(layout, camera, effects)
                }) {
                    warn!("Options menu init failed: {}", err);
                }
            }));
            None
        }
        "MapSelectMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, _, effects| {
                if let Err(err) = effects.with_map_select_menu(|menu, effects| {
                    menu.init_with_effects(layout, None, effects)
                }) {
                    warn!("Map select menu init failed: {}", err);
                }
            }));
            None
        }
        "CreditsMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, _, effects| {
                crate::gui::callbacks::owned_credits_menu::init(layout, effects)
            }));
            None
        }
        "LanLobbyMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, _, effects| {
                if let Err(err) = effects.with_lan_lobby_menu(|menu, effects| {
                    menu.init_with_effects(layout, None, effects)
                }) {
                    warn!("LAN lobby menu init failed: {}", err);
                }
            }));
            None
        }
        "InGamePopupMessageInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, _, effects| {
                in_game_popup_message_init(layout, None, effects);
            }));
            None
        }
        "PopupCommunicatorInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, _, effects| {
                effects.with_manager(|manager, effects| {
                    popup_communicator_init(layout, None, manager, effects)
                });
            }));
            None
        }
        "PopupJoinGameInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, _, effects| {
                popup_join_game_init(layout, None);
            }));
            None
        }
        "SaveLoadMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                save_load_menu_init(layout, data, effects);
            }));
            None
        }
        "SaveLoadMenuFullScreenInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                save_load_menu_full_screen_init(layout, data, effects);
            }));
            None
        }
        "PopupReplayInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                effects.with_manager(|manager, effects| {
                    popup_replay_init(layout, data, manager, effects)
                });
            }));
            None
        }
        "ReplayMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                replay_menu_init(layout, data, effects);
            }));
            None
        }
        "ChallengeMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                challenge_menu_init(layout, data, effects);
            }));
            None
        }
        "DifficultySelectInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                difficulty_select_init(layout, data, effects);
            }));
            None
        }
        "KeyboardOptionsMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                keyboard_options_menu_init(layout, data, effects);
            }));
            None
        }
        "GameSpyPlayerInfoOverlayInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                popup_player_info_init(layout, data);
            }));
            None
        }
        "ScoreScreenInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                score_screen_init(layout, None, effects);
            }));
            None
        }
        "SkirmishMapSelectMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                skirmish_map_select_menu_init(layout, None, effects);
            }));
            None
        }
        "SkirmishGameOptionsMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                skirmish_game_options_menu_init(layout, None, effects);
            }));
            None
        }
        "LanMapSelectMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                lan_map_select_menu_init(layout, None, effects);
            }));
            None
        }
        "LanGameOptionsMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                lan_game_options_menu_init(layout, None, effects);
            }));
            None
        }
        "PopupHostGameInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                popup_host_game_init(layout, data);
            }));
            None
        }
        "PopupLadderSelectInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                popup_ladder_select_init(layout, data);
            }));
            None
        }
        "RCGameDetailsMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                rc_game_details_menu_init(layout, data);
            }));
            None
        }
        "DownloadMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                effects.with_manager(|manager, effects| {
                    download_menu_init(layout, None, manager, effects)
                });
            }));
            None
        }
        "GameInfoWindowInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                effects.with_manager(|manager, effects| {
                    game_info_window_init(layout, None, manager, effects.window_manager_owner)
                });
            }));
            None
        }
        "NetworkDirectConnectInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                network_direct_connect_init(layout, data, effects);
            }));
            None
        }
        "WOLLoginMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_login_menu_init(layout, data);
            }));
            None
        }
        "WOLLocaleSelectInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_locale_select_init(layout, data);
            }));
            None
        }
        "WOLMessageWindowInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_message_window_init(layout, data);
            }));
            None
        }
        "WOLBuddyOverlayInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_buddy_overlay_init(layout, data);
            }));
            None
        }
        "WOLBuddyOverlayRCMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_buddy_overlay_rc_menu_init(layout, data);
            }));
            None
        }
        "WOLStatusMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_status_menu_init(layout, data);
            }));
            None
        }
        "WOLWelcomeMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_welcome_menu_init(layout, data);
            }));
            None
        }
        "WOLLobbyMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_lobby_menu_init(layout, data, effects);
            }));
            None
        }
        "WOLLadderScreenInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_ladder_screen_init(layout, data);
            }));
            None
        }
        "WOLMapSelectMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_map_select_menu_init(layout, data);
            }));
            None
        }
        "WOLGameSetupMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_game_setup_menu_init(layout, data);
            }));
            None
        }
        "WOLQuickMatchMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_quick_match_menu_init(layout, data);
            }));
            None
        }
        "WOLQMScoreScreenInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_qm_score_screen_init(layout, data);
            }));
            None
        }
        "WOLCustomScoreScreenInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_custom_score_screen_init(layout, data);
            }));
            None
        }
        "MarketingScreenInit" => {
            layout.init_callback_with_effects = Some(Box::new(|_, _, effects| {}));
            None
        }
        other => {
            warn!("Unknown layout init callback: {}", other);
            None
        }
    };
}

pub(super) fn bind_update(layout: &mut WindowLayout, name: &str) {
    layout.update_callback = match name {
        "MainMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, _, effects| {
                if let Err(err) =
                    effects.with_main_menu(|menu, effects| menu.update(layout, None, effects))
                {
                    warn!("Main menu update failed: {}", err);
                }
            }));
            None
        }
        "SinglePlayerMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, _, effects| {
                if let Err(err) = effects.with_single_player_menu(|menu, effects| {
                    menu.update_with_effects(layout, None, effects)
                }) {
                    warn!("Single player menu update failed: {}", err);
                }
            }));
            None
        }
        "OptionsMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, _, effects| {
                if let Err(err) =
                    effects.with_options_menu(|menu, effects| menu.update(layout, None, effects))
                {
                    warn!("Options menu update failed: {}", err);
                }
            }));
            None
        }
        "MapSelectMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, _, effects| {
                if let Err(err) = effects.with_map_select_menu(|menu, effects| {
                    menu.update_with_effects(layout, None, effects)
                }) {
                    warn!("Map select menu update failed: {}", err);
                }
            }));
            None
        }
        "CreditsMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, _, effects| {
                crate::gui::callbacks::owned_credits_menu::update(layout, effects)
            }));
            None
        }
        "LanLobbyMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, _, effects| {
                if let Err(err) =
                    effects.with_lan_lobby_menu(|menu, effects| menu.update(layout, None, effects))
                {
                    warn!("LAN lobby menu update failed: {}", err);
                }
            }));
            None
        }
        "PopupCommunicatorUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, _, effects| {
                popup_communicator_update(layout, None);
            }));
            None
        }
        "SaveLoadMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                save_load_menu_update(layout, data, effects);
            }));
            None
        }
        "PopupReplayUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                effects.with_manager(|manager, effects| {
                    popup_replay_update(layout, data, manager, effects)
                });
            }));
            None
        }
        "ReplayMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                replay_menu_update(layout, data, effects);
            }));
            None
        }
        "ChallengeMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                challenge_menu_update(layout, data, effects)
            }));
            None
        }
        "KeyboardOptionsMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                keyboard_options_menu_update(layout, data);
            }));
            None
        }
        "GameSpyPlayerInfoOverlayUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                popup_player_info_update(layout, data);
            }));
            None
        }
        "PopupHostGameUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                popup_host_game_update(layout, data);
            }));
            None
        }
        "PopupLadderSelectUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                popup_ladder_select_update(layout, data);
            }));
            None
        }
        "DownloadMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                effects.with_manager(|manager, effects| {
                    download_menu_update(layout, None, manager, effects)
                });
            }));
            None
        }
        "ScoreScreenUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                score_screen_update(layout, None, effects);
            }));
            None
        }
        "SkirmishMapSelectMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                skirmish_map_select_menu_update(layout, None);
            }));
            None
        }
        "SkirmishGameOptionsMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                skirmish_game_options_menu_update(layout, None, effects);
            }));
            None
        }
        "LanMapSelectMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                lan_map_select_menu_update(layout, None);
            }));
            None
        }
        "LanGameOptionsMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                lan_game_options_menu_update(layout, None, effects);
            }));
            None
        }
        "NetworkDirectConnectUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                network_direct_connect_update(layout, data);
            }));
            None
        }
        "WOLLoginMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_login_menu_update(layout, data);
            }));
            None
        }
        "WOLLocaleSelectUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_locale_select_update(layout, data);
            }));
            None
        }
        "WOLMessageWindowUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_message_window_update(layout, data);
            }));
            None
        }
        "WOLBuddyOverlayUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_buddy_overlay_update(layout, data);
            }));
            None
        }
        "WOLStatusMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_status_menu_update(layout, data);
            }));
            None
        }
        "WOLWelcomeMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_welcome_menu_update(layout, data);
            }));
            None
        }
        "WOLLobbyMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_lobby_menu_update(layout, data);
            }));
            None
        }
        "WOLLadderScreenUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_ladder_screen_update(layout, data);
            }));
            None
        }
        "WOLMapSelectMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_map_select_menu_update(layout, data);
            }));
            None
        }
        "WOLGameSetupMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_game_setup_menu_update(layout, data);
            }));
            None
        }
        "WOLQuickMatchMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_quick_match_menu_update(layout, data);
            }));
            None
        }
        "WOLQMScoreScreenUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_qm_score_screen_update(layout, data);
            }));
            None
        }
        "WOLCustomScoreScreenUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_custom_score_screen_update(layout, data);
            }));
            None
        }
        "MarketingScreenUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|_, _, effects| {}));
            None
        }
        other => {
            warn!("Unknown layout update callback: {}", other);
            None
        }
    };
}

pub(super) fn bind_shutdown(layout: &mut WindowLayout, name: &str) {
    layout.shutdown_callback = match name {
        "MainMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                if let Err(err) = effects.with_main_menu(|menu, effects| {
                    menu.shutdown(layout, as_any_ref(data), effects)
                }) {
                    warn!("Main menu shutdown failed: {err}");
                }
            }));
            None
        }
        "SinglePlayerMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                if let Err(err) = effects
                    .with_single_player_menu(|menu, effects| menu.shutdown(layout, None, effects))
                {
                    warn!("Single player menu shutdown failed: {}", err);
                }
            }));
            None
        }
        "OptionsMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                if let Err(err) =
                    effects.with_options_menu(|menu, effects| menu.shutdown(layout, None, effects))
                {
                    warn!("Options menu shutdown failed: {}", err);
                }
            }));
            None
        }
        "MapSelectMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                if let Err(err) = effects
                    .with_map_select_menu(|menu, effects| menu.shutdown(layout, None, effects))
                {
                    warn!("Map select menu shutdown failed: {}", err);
                }
            }));
            None
        }
        "CreditsMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, _, effects| {
                crate::gui::callbacks::owned_credits_menu::shutdown(layout, effects)
            }));
            None
        }
        "LanLobbyMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                if let Err(err) = effects
                    .with_lan_lobby_menu(|menu, effects| menu.shutdown(layout, None, effects))
                {
                    warn!("LAN lobby menu shutdown failed: {}", err);
                }
            }));
            None
        }
        "PopupCommunicatorShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                popup_communicator_shutdown(layout, as_any_ref(data));
            }));
            None
        }
        "SaveLoadMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                save_load_menu_shutdown(layout, as_any_ref(data), effects);
            }));
            None
        }
        "PopupReplayShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                popup_replay_shutdown(layout, as_any_ref(data), effects);
            }));
            None
        }
        "ReplayMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                replay_menu_shutdown(layout, as_any_ref(data), effects);
            }));
            None
        }
        "ChallengeMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                challenge_menu_shutdown(layout, as_any_ref(data), effects);
            }));
            None
        }
        "KeyboardOptionsMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                keyboard_options_menu_shutdown(layout, as_any_ref(data), effects);
            }));
            None
        }
        "PopupLadderSelectShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                popup_ladder_select_shutdown(layout, as_any_ref(data));
            }));
            None
        }
        "GameSpyPlayerInfoOverlayShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                popup_player_info_shutdown(layout, as_any_ref(data));
            }));
            None
        }
        "DownloadMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                download_menu_shutdown(layout, data, effects.window_manager_owner);
            }));
            None
        }
        "ScoreScreenShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                score_screen_shutdown(layout, data, effects);
            }));
            None
        }
        "SkirmishMapSelectMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                skirmish_map_select_menu_shutdown(layout, data, effects);
            }));
            None
        }
        "SkirmishGameOptionsMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                skirmish_game_options_menu_shutdown(layout, data, effects);
            }));
            None
        }
        "LanMapSelectMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                lan_map_select_menu_shutdown(layout, data, effects);
            }));
            None
        }
        "LanGameOptionsMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                lan_game_options_menu_shutdown(layout, data, effects);
            }));
            None
        }
        "NetworkDirectConnectShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                network_direct_connect_shutdown(layout, as_any_ref(data));
            }));
            None
        }
        "WOLLoginMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_login_menu_shutdown(layout, as_any_ref(data));
            }));
            None
        }
        "WOLLocaleSelectShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_locale_select_shutdown(layout, as_any_ref(data));
            }));
            None
        }
        "WOLMessageWindowShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_message_window_shutdown(layout, as_any_ref(data));
            }));
            None
        }
        "WOLBuddyOverlayShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_buddy_overlay_shutdown(layout, as_any_ref(data));
            }));
            None
        }
        "WOLStatusMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_status_menu_shutdown(layout, as_any_ref(data));
            }));
            None
        }
        "WOLWelcomeMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_welcome_menu_shutdown(layout, as_any_ref(data));
            }));
            None
        }
        "WOLLobbyMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_lobby_menu_shutdown(layout, as_any_ref(data), effects);
            }));
            None
        }
        "WOLLadderScreenShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_ladder_screen_shutdown(layout, as_any_ref(data));
            }));
            None
        }
        "WOLMapSelectMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_map_select_menu_shutdown(layout, as_any_ref(data));
            }));
            None
        }
        "WOLGameSetupMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_game_setup_menu_shutdown(layout, as_any_ref(data));
            }));
            None
        }
        "WOLQuickMatchMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_quick_match_menu_shutdown(layout, as_any_ref(data));
            }));
            None
        }
        "WOLQMScoreScreenShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_qm_score_screen_shutdown(layout, as_any_ref(data));
            }));
            None
        }
        "WOLCustomScoreScreenShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                wol_custom_score_screen_shutdown(layout, as_any_ref(data));
            }));
            None
        }
        "ChallengeLoadScreenShutdown"
        | "MarketingScreenShutdown"
        | "SinglePlayerLoadScreenShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|_, _, effects| {}));
            None
        }
        other => {
            warn!("Unknown layout shutdown callback: {}", other);
            None
        }
    };
}
