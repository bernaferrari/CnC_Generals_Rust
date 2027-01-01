pub fn score_screen_init(
    layout: &WindowLayout,
    _user_data: Option<&mut dyn std::any::Any>,
    effects: &mut WindowEventEffects<'_>,
) {
    {
        let lobby = get_skirmish_setup(effects.window_manager_owner);
        effects.score_screen_mut().skirmish_setup = Some(lobby);
    }
    {
        let value = true;
        effects.score_screen_mut().play_music = value
    };
    set_dont_show_main_menu(effects, true);
    {
        let value = false;
        effects.score_screen_mut().button_is_finish_campaign = value
    };

    {
        let value = name_to_id("ScoreScreen.wnd:ParentScoreScreen");
        effects.score_screen_mut().parent_id = value
    };
    {
        let value = name_to_id("ScoreScreen.wnd:ButtonOk");
        effects.score_screen_mut().button_ok_id = value
    };
    {
        let value = name_to_id("ScoreScreen.wnd:TextEntryChat");
        effects.score_screen_mut().text_entry_chat_id = value
    };
    {
        let value = name_to_id("ScoreScreen.wnd:ButtonEmote");
        effects.score_screen_mut().button_emote_id = value
    };
    {
        let value = name_to_id("ScoreScreen.wnd:ListboxChatWindowScoreScreen");
        effects.score_screen_mut().listbox_chat_id = value
    };
    {
        let value = name_to_id("ScoreScreen.wnd:ListboxWarschoolAdvice");
        effects.score_screen_mut().listbox_academy_id = value
    };
    {
        let value = name_to_id("ScoreScreen.wnd:StaticTextWarSchool");
        effects.score_screen_mut().static_text_academy_title_id = value
    };
    {
        let value = name_to_id("ScoreScreen.wnd:ChatBoxBorder");
        effects.score_screen_mut().chat_box_border_id = value
    };
    {
        let value = name_to_id("ScoreScreen.wnd:ButtonBuddy");
        effects.score_screen_mut().button_buddies_id = value
    };
    {
        let value = name_to_id("ScoreScreen.wnd:ButtonContinue");
        effects.score_screen_mut().button_continue_id = value
    };
    {
        let value = name_to_id("ScoreScreen.wnd:ButtonSaveReplay");
        effects.score_screen_mut().button_save_replay_id = value
    };
    {
        let value = name_to_id("ScoreScreen.wnd:MainBackdrop");
        effects.score_screen_mut().backdrop_id = value
    };

    {
        let value = effects.with_manager(|manager, effects| {
            manager.get_window_by_id(effects.score_screen().parent_id)
        });
        effects.score_screen_mut().parent = value
    };
    {
        let value = find_child(
            &effects.score_screen().parent.clone(),
            "ScoreScreen.wnd:ButtonOk",
        );
        effects.score_screen_mut().button_ok = value
    };
    {
        let value = find_child(
            &effects.score_screen().parent.clone(),
            "ScoreScreen.wnd:TextEntryChat",
        );
        effects.score_screen_mut().text_entry_chat = value
    };
    {
        let value = find_child(
            &effects.score_screen().parent.clone(),
            "ScoreScreen.wnd:ButtonEmote",
        );
        effects.score_screen_mut().button_emote = value
    };
    {
        let value = find_child(
            &effects.score_screen().parent.clone(),
            "ScoreScreen.wnd:ListboxChatWindowScoreScreen",
        );
        effects.score_screen_mut().listbox_chat = value
    };
    {
        let value = find_child(
            &effects.score_screen().parent.clone(),
            "ScoreScreen.wnd:ListboxWarschoolAdvice",
        );
        effects.score_screen_mut().listbox_academy = value
    };
    {
        let value = find_child(
            &effects.score_screen().parent.clone(),
            "ScoreScreen.wnd:StaticTextWarSchool",
        );
        effects.score_screen_mut().static_text_academy_title = value
    };
    {
        let value = find_child(
            &effects.score_screen().parent.clone(),
            "ScoreScreen.wnd:ChatBoxBorder",
        );
        effects.score_screen_mut().chat_box_border = value
    };
    {
        let value = find_child(
            &effects.score_screen().parent.clone(),
            "ScoreScreen.wnd:ButtonContinue",
        );
        effects.score_screen_mut().button_continue = value
    };
    {
        let value = find_child(
            &effects.score_screen().parent.clone(),
            "ScoreScreen.wnd:ButtonBuddy",
        );
        effects.score_screen_mut().button_buddies = value
    };
    {
        let value = find_child(
            &effects.score_screen().parent.clone(),
            "ScoreScreen.wnd:StaticTextGameSaveComplete",
        );
        effects.score_screen_mut().static_text_game_saved = value
    };
    {
        let value = find_child(
            &effects.score_screen().parent.clone(),
            "ScoreScreen.wnd:MainBackdrop",
        );
        effects.score_screen_mut().backdrop = value
    };
    {
        let value = find_child(
            &effects.score_screen().parent.clone(),
            "ScoreScreen.wnd:BigPortrait",
        );
        effects.score_screen_mut().challenge_portrait = value
    };
    {
        let value = find_child(
            &effects.score_screen().parent.clone(),
            "ScoreScreen.wnd:ChallengeWinLossText",
        );
        effects.score_screen_mut().challenge_win_loss_text = value
    };
    {
        let value = find_child(
            &effects.score_screen().parent.clone(),
            "ScoreScreen.wnd:GeneralRemarks",
        );
        effects.score_screen_mut().challenge_remarks = value
    };
    {
        let value = find_child(
            &effects.score_screen().parent.clone(),
            "ScoreScreen.wnd:GadgetParent",
        );
        effects.score_screen_mut().gadget_parent = value
    };

    {
        let parent = effects.score_screen().parent.clone();
        let button = find_child(&parent, "ScoreScreen.wnd:ButtonSaveReplay");
        {
            let state = effects.score_screen_mut();
            state.button_save_replay = button
        };
    }
    {
        let value = false;
        effects.score_screen_mut().override_player_display_name = value
    };
    {
        effects.score_screen_mut().recorded_replay = None
    };
    {
        let value = false;
        effects.score_screen_mut().can_save_replay = value
    };
    {
        let value = None;
        effects.score_screen_mut().pending_final_victory_movie = value
    };
    {
        let value = false;
        effects.score_screen_mut().waiting_for_final_victory_movie = value
    };
    effects.score_screen_mut().waiting_for_mission_checkpoint = false;

    let owned_replay = effects.score_screen().parent.as_ref().and_then(|window| {
        window
            .borrow()
            .get_user_data::<ScoreScreenAcademySnapshot>()
            .map(|snapshot| snapshot.recorded_replay.clone())
    });
    let enabled = match owned_replay {
        Some(replay) => {
            let available = replay.is_some();
            let state = effects.score_screen_mut();
            state.recorded_replay = replay;
            state.can_save_replay = available;
            available
        }
        None => get_recorder().lock().is_ok_and(|recorder| {
            effects.score_screen_mut().can_save_replay = recorder.is_recording();
            recorder.get_mode() != RecorderMode::None
        }),
    };

    effects.with_manager(|manager, effects| {
        hide_window(
            &effects.score_screen().static_text_game_saved.clone(),
            true,
            manager,
        )
    });
    if let Some(button) = effects.score_screen().button_save_replay.clone() {
        let _ = button.borrow_mut().enable(enabled);
    }

    {
        let value = false;
        effects.score_screen_mut().need_finish_singleplayer_init = value
    };

    let receiving_single_player = effects.score_screen().parent.as_ref().and_then(|window| {
        window
            .borrow()
            .get_user_data::<ScoreScreenAcademySnapshot>()
            .and_then(|snapshot| snapshot.is_single_player)
    });
    let receiving_skirmish = effects.score_screen().parent.as_ref().and_then(|window| {
        window
            .borrow()
            .get_user_data::<ScoreScreenAcademySnapshot>()
            .and_then(|snapshot| snapshot.is_skirmish)
    });
    let session_port = effects.session_port();
    let replay_multiplayer = effects.score_screen().parent.as_ref().and_then(|window| {
        window.borrow().get_user_data::<ScoreScreenAcademySnapshot>()
            .map(|snapshot| snapshot.replay_multiplayer)
    }).unwrap_or_else(|| {
        let in_replay = session_port
            .as_deref()
            .map(|port| port.is_in_replay_game())
            .unwrap_or_else(TheGameLogic::is_in_replay_game);
        in_replay.then(|| {
            get_recorder().lock().is_ok_and(|recorder| recorder.is_multiplayer())
        })
    });
    let game_mode = session_port
        .as_deref()
        .map(|port| port.get_game_mode())
        .unwrap_or_else(TheGameLogic::get_game_mode);
    if let Some(multiplayer) = replay_multiplayer {
        let port = session_port.as_deref();
        effects.with_manager(|manager, effects| {
            let state = effects.score_screen_mut();
            hide_window(&state.button_save_replay, true, manager);
            if multiplayer {
                init_replay_multiplayer(state, manager, port);
            } else {
                state.override_player_display_name = true;
                init_replay_single_player(state, manager, port);
            }
            manager.transition_set_group("ScoreScreenShow", false, None);
        });
    } else if receiving_single_player == Some(true) {
        // Match the original single-player branch: the score row uses the GUI
        // generic Player label and replay saving is unavailable here.
        effects.score_screen_mut().override_player_display_name = true;
        init_single_player(effects);
        if let Some(parent) = effects.score_screen().parent.clone().as_ref() {
            if let Some(button) = parent
                .borrow()
                .find_child_by_id(effects.score_screen().button_save_replay_id)
            {
                let _ = effects
                    .with_manager(|manager, effects| button.borrow_mut().hide(true, manager));
            }
        }
    } else if receiving_skirmish == Some(true) {
        let port = session_port.as_deref();
        effects.with_manager(|manager, effects| {
            init_skirmish(effects.score_screen_mut(), manager, port)
        });
    } else if game_mode == GAME_INTERNET {
        let port = session_port.as_deref();
        effects.with_manager(|manager, effects| {
            init_internet_multiplayer(effects.score_screen_mut(), manager, port)
        });
        effects.with_manager(|manager, effects| {
            manager.transition_set_group("ScoreScreenShow", false, None)
        });
    } else if game_mode == GAME_LAN {
        let port = session_port.as_deref();
        effects.with_manager(|manager, effects| {
            init_lan_multiplayer(effects.score_screen_mut(), manager, port)
        });
        effects.with_manager(|manager, effects| {
            manager.transition_set_group("ScoreScreenShow", false, None)
        });
    } else if game_mode == GAME_SKIRMISH {
        let port = session_port.as_deref();
        effects.with_manager(|manager, effects| {
            init_skirmish(effects.score_screen_mut(), manager, port)
        });
        effects.with_manager(|manager, effects| {
            manager.transition_set_group("ScoreScreenShow", false, None)
        });
    } else {
        {
            let value = true;
            effects.score_screen_mut().override_player_display_name = value
        };
        init_single_player(effects);
        if let Some(parent) = effects.score_screen().parent.clone().as_ref() {
            if let Some(button) = parent
                .borrow()
                .find_child_by_id(effects.score_screen().button_save_replay_id)
            {
                let _ = effects
                    .with_manager(|manager, effects| button.borrow_mut().hide(true, manager));
            }
        }
    }

    if effects
        .campaign_manager
        .as_deref()
        .and_then(CampaignManager::get_current_campaign)
        .is_some_and(Campaign::is_challenge_campaign)
    {
        if let Some(parent) = effects.score_screen().parent.clone().as_ref() {
            if let Some(button) = parent
                .borrow()
                .find_child_by_id(effects.score_screen().button_save_replay_id)
            {
                let _ = button.borrow_mut().enable(false);
                let _ = effects
                    .with_manager(|manager, effects| button.borrow_mut().hide(true, manager));
            }
        }
    }

    effects.with_manager(|manager, effects| layout.hide(manager, false));
    if let Some(parent) = effects.score_screen().parent.clone().as_ref() {
        let _ = effects.with_manager(|manager, effects| manager.activate_window(parent));
    }
    set_replay_was_pressed(effects, false);
    effects.with_manager(|manager, effects| populate_owned_academy_widgets(layout, manager));
}

pub fn score_screen_update(
    layout: &WindowLayout,
    _user_data: Option<&mut dyn std::any::Any>,
    effects: &mut WindowEventEffects<'_>,
) {
    if let Some(popup) = effects.score_screen().popup_replay_layout.clone().as_ref() {
        if !popup.borrow().is_hidden() {
            let popup_ref = popup.borrow();
            effects.with_manager(|receiving_manager, effects| {
                popup_replay_update(&popup_ref, None, receiving_manager, effects)
            });
        }
    }

    let completed_init = effects.score_screen().need_finish_singleplayer_init;
    if completed_init {
        finish_single_player_init(effects, None);
        {
            let value = false;
            effects.score_screen_mut().need_finish_singleplayer_init = value
        };
    }

    if effects.score_screen().waiting_for_mission_checkpoint {
        return;
    }
    update_final_victory_movie_wait(effects);
    update_score_screen_music(effects);

    if completed_init {
        effects.with_manager(|manager, effects| populate_owned_academy_widgets(layout, manager));
    }
}

pub fn score_screen_shutdown(
    layout: &WindowLayout,
    _user_data: Option<&mut dyn std::any::Any>,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) {
    set_dont_show_main_menu(effects, false);

    effects.with_manager(|manager, _effects| layout.hide(manager, true));
    queue_shell_shutdown_complete(effects, false);

    // C++ ScoreScreen shutdown: StopTheMusicFade in this client's menu audio.
    if effects.has_menu_audio() {
        effects.stop_the_music_fade();
    }
}

pub fn score_screen_input(
    window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut WindowEventEffects<'_>,
) -> WindowMsgHandled {
    if msg != WindowMessage::Char || data1 != KEY_ESC {
        return WindowMsgHandled::Ignored;
    }

    if (data2 & KEY_STATE_UP) != 0 {
        let button_ok = name_to_id("ScoreScreen.wnd:ButtonOk") as u32;
        window.send_system_message(
            WindowMessage::GadgetSelected,
            button_ok as WindowMsgData,
            0,
            effects,
        );
    }

    WindowMsgHandled::Handled
}

pub fn score_screen_system(
    _window: &mut GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut WindowEventEffects<'_>,
) -> WindowMsgHandled {
    // C++ focus/teardown notifications do not touch persistent score state.
    // They may re-enter synchronously during a transition below.
    if msg == WindowMessage::Destroy {
        return WindowMsgHandled::Handled;
    }
    if msg == WindowMessage::InputFocus {
        return write_input_focus_response(data1, data2, true);
    }
    match msg {
        WindowMessage::GadgetSelected => {
            let state = effects.score_screen();
            if state.need_finish_singleplayer_init
                || state.waiting_for_mission_checkpoint
                || state.waiting_for_final_victory_movie
            {
                return WindowMsgHandled::Handled;
            }
            let control_id = data1 as i32;
            effects.with_manager(|manager, effects| {
                manager.transition_remove("ScoreScreenShow", true, Some(&mut *_window))
            });
            set_replay_was_pressed(effects, false);

            if control_id == effects.score_screen().button_ok_id {
                queue_shell_pop(effects);
                if let Some(manager) = effects.campaign_manager.as_deref_mut() {
                    manager.set_campaign("");
                }
            } else if control_id == effects.score_screen().button_continue_id {
                if !effects.score_screen().button_is_finish_campaign {
                    set_replay_was_pressed(effects, true);
                }
                if effects.score_screen().screen_type == ScoreScreenType::SinglePlayer {
                    let map_name = effects
                        .campaign_manager
                        .as_deref()
                        .and_then(CampaignManager::get_current_map)
                        .unwrap_or_default();
                    if map_name.is_empty() {
                        set_replay_was_pressed(effects, false);
                        queue_shell_pop(effects);
                    } else {
                        // C++ CheckForCDAtGameStart(startNextCampaignGame)
                        check_for_cd_at_game_start(Box::new(start_next_campaign_game), effects);
                    }
                }
            } else if control_id == effects.score_screen().button_save_replay_id {
                // The input callback still holds the score root and Save Replay button.
                // Creating and raising the popup changes the root list.
                effects.queue_window_operation(|manager, effects| {
                    let layout = if let Some(layout) = effects.score_screen().popup_replay_layout.clone() {
                        layout
                    } else {
                        let Ok((layout, _)) = manager.create_layout_with_windows(
                            "Menus/PopupReplay.wnd", effects,
                        ) else {
                            return;
                        };
                        effects.score_screen_mut().popup_replay_layout = Some(layout.clone());
                        layout
                    };
                    effects.with_receiving_manager(manager, |effects| {
                        layout.borrow().run_init_with_effects(None, effects);
                    });
                    score_screen_enable_controls(false, effects);
                    let mut layout = layout.borrow_mut();
                    layout.hide_with_manager(manager, false);
                    layout.bring_forward(manager);
                });
            }

            WindowMsgHandled::Handled
        }
        WindowMessage::GadgetEditDone => {
            let control_id = data1 as i32;
            if control_id == effects.score_screen().text_entry_chat_id {
                if let Some(entry) = effects.score_screen().text_entry_chat.clone() {
                    effects.with_window_mut(&entry, |entry| {
                        if let Some(widget) = entry.text_entry_mut() {
                            widget.set_text(String::new());
                        }
                    });
                }
            }
            WindowMsgHandled::Handled
        }
        _ => WindowMsgHandled::Ignored,
    }
}
