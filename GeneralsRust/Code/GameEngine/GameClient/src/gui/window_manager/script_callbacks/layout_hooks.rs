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
        "InGamePopupMessageInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, _, effects| {
                in_game_popup_message_init(layout, None, effects);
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
        "ScoreScreenInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                score_screen_init(layout, None, effects);
            }));
            None
        }
        "SkirmishGameOptionsMenuInit" => {
            layout.init_callback_with_effects = Some(Box::new(|layout, data, effects| {
                skirmish_game_options_menu_init(layout, None, effects);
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
        "SaveLoadMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                save_load_menu_update(layout, data, effects);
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
        "ScoreScreenUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                score_screen_update(layout, None, effects);
            }));
            None
        }
        "SkirmishGameOptionsMenuUpdate" => {
            layout.update_callback_with_effects = Some(Box::new(|layout, data, effects| {
                skirmish_game_options_menu_update(layout, None, effects);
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
        "SaveLoadMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                save_load_menu_shutdown(layout, as_any_ref(data), effects);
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
        "ScoreScreenShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                score_screen_shutdown(layout, data, effects);
            }));
            None
        }
        "SkirmishGameOptionsMenuShutdown" => {
            layout.shutdown_callback_with_effects = Some(Box::new(|layout, data, effects| {
                skirmish_game_options_menu_shutdown(layout, data, effects);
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
