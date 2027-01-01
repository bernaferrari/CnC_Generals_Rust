fn name_to_id(name: &str) -> i32 {
    NameKeyGenerator::name_to_key(name) as i32
}

fn find_child(
    parent: &Option<Rc<RefCell<GameWindow>>>,
    name: &str,
) -> Option<Rc<RefCell<GameWindow>>> {
    parent
        .as_ref()
        .and_then(|parent| parent.borrow().find_child_by_id(name_to_id(name)))
}

fn set_text(win: &Rc<RefCell<GameWindow>>, text: &str) {
    let _ = win.borrow_mut().set_text(text);
}

fn set_text_color(win: &Rc<RefCell<GameWindow>>, color: u32) {
    let border = win.borrow().get_enabled_text_border_color();
    win.borrow_mut().set_enabled_text_colors(color, border);
}

fn hide_window(
    win: &Option<Rc<RefCell<GameWindow>>>,
    hide: bool,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    if let Some(win) = win {
        let _ = win.borrow_mut().hide(hide, receiving_manager);
    }
}

fn set_window_image(win: &Option<Rc<RefCell<GameWindow>>>, image_name: &str) {
    let Some(win) = win else {
        return;
    };
    if image_name.is_empty() {
        return;
    }

    let mut image = crate::gui::game_window::Image {
        name: image_name.to_string(),
        width: 0,
        height: 0,
    };
    if let Some(collection) = crate::display::image::get_mapped_image_collection().try_read() {
        if let Some(found) = collection.find_image_by_name(image_name) {
            image.width = found.get_image_width();
            image.height = found.get_image_height();
        }
    }

    let mut win_guard = win.borrow_mut();
    if win_guard.set_enabled_image(0, image).is_ok() {
        win_guard.set_status(WindowStatus::IMAGE);
    }
}

fn score_screen_music_from_game_info_slot(
    lobby: &std::sync::Mutex<crate::gui::skirmish_setup::SkirmishSetup>,
    manager: Option<&CampaignManager>,
) -> String {
    // C++ ScoreScreenUpdate: TheGameInfo slot template, FactionObserver if < 0.
    // Must not touch PlayerList — clearGameData runs before the first Update.
    game_engine::common::ini::ensure_player_templates_loaded();
    let store = game_engine::common::rts::player_template::get_player_template_store();
    let template_index = score_screen_local_slot_template_index(lobby, manager);
    let template = if template_index >= 0 {
        usize::try_from(template_index)
            .ok()
            .and_then(|index| store.get_nth_player_template(index))
    } else {
        store.find_template("FactionObserver")
    };
    template
        .map(|pt| pt.get_score_screen_music().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_default()
}

fn score_screen_local_slot_template_index(
    lobby: &std::sync::Mutex<crate::gui::skirmish_setup::SkirmishSetup>,
    manager: Option<&CampaignManager>,
) -> i32 {
    let from_info = |game: &SkirmishLobby| {
        if !game.is_in_game() {
            return None;
        }
        let slot_num = game.get_local_slot_num();
        if slot_num < 0 {
            return None;
        }
        game.get_slot(slot_num as usize)
            .map(|slot| slot.get_player_template())
    };
    let from_lobby = {
        let guard = match lobby.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        from_info(guard.lobby())
    };
    if let Some(index) = from_lobby {
        return index;
    }
    manager
        .and_then(|manager| {
            let index = manager.challenge_local_slot_index()?;
            let info = manager.challenge_game_info()?;
            Some(info.slots[index].player_template)
        })
        .unwrap_or(-1)
}

fn update_score_screen_music(effects: &mut WindowEventEffects<'_>) {
    if !effects.score_screen().play_music {
        return;
    }
    effects.score_screen_mut().play_music = false;
    if !effects.has_menu_audio() {
        return;
    }
    let lobby = get_skirmish_setup(effects.window_manager_owner);
    let music_name =
        score_screen_music_from_game_info_slot(&lobby, effects.campaign_manager.as_deref());
    if !music_name.is_empty() {
        // C++ ScoreScreen.cpp: StopTheMusicFade, fading play, update, in this
        // client's menu audio service.
        effects.stop_the_music_fade();
        effects.play_fading_menu_audio(&music_name);
        effects.pump_menu_audio();
    }
}

pub fn score_screen_enable_controls(enable: bool, effects: &mut WindowEventEffects<'_>) {
    {
        let state = effects.score_screen_mut();
        if let Some(button_ok) = state.button_ok.as_ref() {
            if !button_ok.borrow().is_hidden() {
                let _ = button_ok.borrow_mut().enable(enable);
            }
        }

        if let Some(button_continue) = state.button_continue.as_ref() {
            if !button_continue.borrow().is_hidden() {
                let _ = button_continue.borrow_mut().enable(enable);
            }
        }

        if let Some(button_buddies) = state.button_buddies.as_ref() {
            if !button_buddies.borrow().is_hidden() {
                let _ = button_buddies.borrow_mut().enable(enable);
            }
        }

        if let Some(button) = state.button_save_replay.as_ref() {
            if !button.borrow().is_hidden() {
                let _ = button.borrow_mut().enable(enable && state.can_save_replay);
            }
        }
    };
}

fn start_next_campaign_game(effects: &mut WindowEventEffects<'_>) {
    if effects.campaign_manager.is_none() {
        return;
    }
    // C++ ScoreScreen.cpp startNextCampaignGame.
    crate::gui::shell::base::queue_shell_operation_with_effects(effects, |shell, effects| {
        let _ = shell.pop_immediate(effects);
        let _ = shell.hide_shell(effects);
    });

    request_next_campaign_game(effects);
}

fn request_next_campaign_game(effects: &mut WindowEventEffects<'_>) {
    let Some(manager) = effects.campaign_manager.as_deref_mut() else {
        return;
    };
    let (pending_file, campaign_name, campaign_player_faction, is_challenge) = {
        let campaign = manager.get_current_campaign();
        (
            manager.get_current_map().unwrap_or_default(),
            campaign
                .map(|campaign| campaign.name.clone())
                .unwrap_or_default(),
            campaign
                .map(|campaign| campaign.player_faction_name.clone())
                .unwrap_or_default(),
            campaign
                .map(|campaign| campaign.is_challenge_campaign())
                .unwrap_or(false),
        )
    };

    let mut challenge_template_num = None;
    let mut game_info_starting_cash = None;
    if is_challenge {
        // C++ rematch: init/clearSlotList/reset/enterGame then set map+slot0.
        manager.init_challenge_game_info();
        let template_num = manager.get_xfer_challenge_generals_player_template_num();
        manager.set_challenge_slot0_and_map(pending_file.clone(), String::new(), template_num);
        challenge_template_num = Some(template_num);
        // C++ rematch initializes a new Challenge GameInfo. Retain that
        // new input, including zero, before the old match is cleared.
        game_info_starting_cash = manager
            .challenge_game_info()
            .map(|info| info.starting_cash);
    }

    if let Some(data) = game_engine::common::ini::get_global_data() {
        let mut data = data.write();
        data.pending_file = pending_file.clone();
    }
    game_engine::common::global_data::write().files.pending_file = pending_file.clone();

    let difficulty = manager.get_game_difficulty() as i32;
    let rank_points = manager.get_rank_points();

    // A continued Challenge can arrive after a shell/load transition where
    // the display path has not yet touched PlayerTemplate.ini. C++ resolves
    // the stored slot through its always-live PlayerTemplateStore here; load
    // the same exact store before converting the saved index back to identity.
    game_engine::common::ini::ensure_player_templates_loaded();
    let challenge_template_name = challenge_template_num.and_then(|template_num| {
        usize::try_from(template_num).ok().and_then(|index| {
            game_engine::common::rts::player_template::get_player_template_store()
                .get_nth_player_template(index)
                .map(|template| template.get_name().to_string())
        })
    });
    let descriptor = HostCampaignLaunchDescriptor {
        map_name: pending_file,
        campaign_name,
        campaign_player_faction,
        is_challenge,
        game_info_starting_cash,
        player_template_name: challenge_template_name,
        player_template_index: challenge_template_num,
        game_mode_code: GAME_SINGLE_PLAYER,
        difficulty_code: difficulty,
        rank_points,
        max_fps: None,
    };
    let clear_previous = is_challenge && effects.menu_world().in_game;
    effects.request_menu_host(MenuHostRequest::StartCampaign {
        descriptor,
        clear_previous,
        source: MenuLaunchSource::ScoreScreen,
    });
}

fn init_single_player(effects: &mut WindowEventEffects<'_>) {
    {
        let value = ScoreScreenType::SinglePlayer;
        effects.score_screen_mut().screen_type = value
    };
    let session_port = effects.session_port();
    if let Some(snapshot) = effects.score_screen().parent.as_ref().and_then(|window| {
        window
            .borrow()
            .get_user_data::<ScoreScreenAcademySnapshot>()
            .cloned()
    }) {
        if let Some(manager) = effects.campaign_manager.as_deref_mut() {
            if let Some(roster) = snapshot.player_roster.as_ref() {
                if let Some(local) = roster.iter().find(|player| player.is_local) {
                    manager.set_rank_points(local.rank_points);
                }
            }
            manager.set_game_difficulty(match snapshot.session_difficulty.unwrap_or(1) {
                0 => CampaignDifficulty::Easy,
                2 => CampaignDifficulty::Hard,
                _ => CampaignDifficulty::Normal,
            });
        }
    } else {
        let __arc_bind = ThePlayerList();
        if let Ok(list) = __arc_bind.read() {
            if let Some(local_player) = list.get_local_player() {
                if let Ok(player) = local_player.read() {
                    if let Some(manager) = effects.campaign_manager.as_deref_mut() {
                        manager.set_rank_points(player.get_skill_points());
                        let difficulty = session_port
                            .as_deref()
                            .map(|port| port.get_global_difficulty())
                            .unwrap_or_else(TheScriptEngine::get_global_difficulty);
                        manager.set_game_difficulty(match difficulty {
                            0 => CampaignDifficulty::Easy,
                            2 => CampaignDifficulty::Hard,
                            _ => CampaignDifficulty::Normal,
                        });
                    }
                }
            }
        }
    }
    let port = session_port.as_deref();
    effects.with_manager(|manager, effects| {
        let state = effects.score_screen_mut();
        grab_single_player_info(state, manager, port);
        // C++ initSinglePlayer covers these controls with BlankWindow; it does
        // not hide ButtonOk/ButtonContinue themselves (ScoreScreen.cpp:732-744).
    });
    {
        let value = true;
        effects.score_screen_mut().need_finish_singleplayer_init = value
    };

    let blank_layout = effects.with_manager(|manager, effects| {
        manager.create_layout("Menus/BlankWindow.wnd".to_string())
    });
    effects.with_manager(|manager, effects| blank_layout.borrow_mut().hide(manager, false));
    effects.with_manager(|manager, effects| blank_layout.borrow_mut().bring_forward(manager));
    // C++ initSinglePlayer: first window winClearStatus(WIN_STATUS_IMAGE).
    if let Some(first) = blank_layout.borrow().get_first_window() {
        first.borrow_mut().clear_status(WindowStatus::IMAGE);
    }
    {
        let value = Some(blank_layout);
        effects.score_screen_mut().blank_layout = value
    };
}

fn init_skirmish(
    state: &mut ScoreScreenState,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    session_port: Option<&dyn generals_presentation::client_ports::ClientUiCallbackPort>,
) {
    state.screen_type = ScoreScreenType::Skirmish;
    grab_multi_player_info(state, receiving_manager, session_port);
    hide_window(&state.text_entry_chat, true, receiving_manager);
    hide_window(&state.button_emote, true, receiving_manager);
    hide_window(&state.chat_box_border, true, receiving_manager);
    hide_window(&state.button_buddies, true, receiving_manager);
    hide_window(&state.button_continue, true, receiving_manager);
    hide_window(&state.listbox_chat, true, receiving_manager);
    hide_window(&state.static_text_game_saved, true, receiving_manager);
}

fn init_lan_multiplayer(
    state: &mut ScoreScreenState,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    session_port: Option<&dyn generals_presentation::client_ports::ClientUiCallbackPort>,
) {
    state.screen_type = ScoreScreenType::Lan;
    grab_multi_player_info(state, receiving_manager, session_port);
    if let Some(text_entry) = state.text_entry_chat.as_ref() {
        if let Some(widget) = text_entry.borrow_mut().text_entry_mut() {
            widget.set_text(String::new());
        }
    }
    hide_window(&state.static_text_game_saved, true, receiving_manager);
    hide_window(&state.text_entry_chat, false, receiving_manager);
    hide_window(&state.button_emote, false, receiving_manager);
    hide_window(&state.button_continue, true, receiving_manager);
    hide_window(&state.listbox_chat, false, receiving_manager);
    hide_window(&state.listbox_academy, true, receiving_manager);
    hide_window(&state.static_text_academy_title, true, receiving_manager);
    hide_window(&state.chat_box_border, false, receiving_manager);
    hide_window(&state.button_buddies, true, receiving_manager);
}

fn init_internet_multiplayer(
    state: &mut ScoreScreenState,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    session_port: Option<&dyn generals_presentation::client_ports::ClientUiCallbackPort>,
) {
    state.screen_type = ScoreScreenType::Internet;
    grab_multi_player_info(state, receiving_manager, session_port);
    if let Some(text_entry) = state.text_entry_chat.as_ref() {
        if let Some(widget) = text_entry.borrow_mut().text_entry_mut() {
            widget.set_text(String::new());
        }
    }
    hide_window(&state.static_text_game_saved, true, receiving_manager);
    hide_window(&state.button_continue, true, receiving_manager);
    hide_window(&state.text_entry_chat, true, receiving_manager);
    hide_window(&state.button_emote, true, receiving_manager);
    hide_window(&state.listbox_chat, false, receiving_manager);
    hide_window(&state.listbox_academy, false, receiving_manager);
    hide_window(&state.static_text_academy_title, false, receiving_manager);
    hide_window(&state.chat_box_border, false, receiving_manager);
    hide_window(&state.button_buddies, false, receiving_manager);
}

fn init_replay_multiplayer(
    state: &mut ScoreScreenState,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    session_port: Option<&dyn generals_presentation::client_ports::ClientUiCallbackPort>,
) {
    state.screen_type = ScoreScreenType::Replay;
    grab_multi_player_info(state, receiving_manager, session_port);
    hide_window(&state.static_text_game_saved, true, receiving_manager);
    hide_window(&state.text_entry_chat, true, receiving_manager);
    hide_window(&state.button_emote, true, receiving_manager);
    hide_window(&state.listbox_chat, true, receiving_manager);
    hide_window(&state.listbox_academy, true, receiving_manager);
    hide_window(&state.static_text_academy_title, true, receiving_manager);
    hide_window(&state.chat_box_border, true, receiving_manager);
    hide_window(&state.button_continue, true, receiving_manager);
    hide_window(&state.button_buddies, true, receiving_manager);
}

fn init_replay_single_player(
    state: &mut ScoreScreenState,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    session_port: Option<&dyn generals_presentation::client_ports::ClientUiCallbackPort>,
) {
    state.screen_type = ScoreScreenType::Replay;
    grab_single_player_info(state, receiving_manager, session_port);
    hide_window(&state.static_text_game_saved, true, receiving_manager);
    hide_window(&state.text_entry_chat, true, receiving_manager);
    hide_window(&state.button_emote, true, receiving_manager);
    hide_window(&state.chat_box_border, true, receiving_manager);
    hide_window(&state.button_continue, true, receiving_manager);
    hide_window(&state.button_buddies, true, receiving_manager);
    hide_window(&state.listbox_chat, true, receiving_manager);
    hide_window(&state.listbox_academy, true, receiving_manager);
    hide_window(&state.static_text_academy_title, true, receiving_manager);
}

fn display_challenge_win_loss(
    state: &mut ScoreScreenState,
    image_name: &str,
    header: &str,
    remarks: &str,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    hide_window(&state.backdrop, true, receiving_manager);
    hide_window(&state.gadget_parent, true, receiving_manager);
    hide_window(&state.challenge_win_loss_text, false, receiving_manager);
    hide_window(&state.challenge_remarks, false, receiving_manager);
    hide_window(&state.challenge_portrait, false, receiving_manager);
    set_window_image(&state.parent, "GeneralsChallengeWinLoss");
    set_window_image(&state.challenge_portrait, image_name);
    if let Some(win) = state.challenge_win_loss_text.as_ref() {
        set_text(win, header);
    }
    if let Some(win) = state.challenge_remarks.as_ref() {
        set_text(win, remarks);
    }
}
