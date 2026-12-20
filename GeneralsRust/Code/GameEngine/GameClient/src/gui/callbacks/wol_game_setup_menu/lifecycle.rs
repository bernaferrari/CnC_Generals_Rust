//! Menu init, shutdown, system message dispatch, and input callbacks for `WOLGameSetupMenu.cpp`.

use super::*;

pub fn wol_game_setup_menu_init(layout: &WindowLayout, _user_data: Option<&dyn std::any::Any>, owner: Option<&crate::gui::window_manager::WindowManagerOwner>) {
    let state_slot = game_setup_state(owner);
    let mut state = state_slot.borrow_mut();

    if with_gamespy_game_info(|info| info.is_game_in_progress()) {
        with_gamespy_game_info_mut(|info| info.set_game_in_progress(false));
        if get_gamespy_info()
            .and_then(|info| {
                info.lock()
                    .ok()
                    .and_then(|guard| guard.is_disconnected_after_game_start())
            })
            .is_some()
        {
            close_all_overlays();
            gs_message_box_ok(
                &GameText::fetch("GUI:GSErrorTitle"),
                &GameText::fetch("GUI:GSDisconnected"),
                None,
            );
            if let Some(info) = get_gamespy_info() {
                if let Ok(mut info) = info.lock() {
                    info.reset();
                }
            }
            let _ = get_shell().pop_immediate();
            return;
        }
        let _ = get_shell().pop_immediate();
        if get_peer_message_queue()
            .and_then(|queue| queue.lock().ok().map(|q| q.is_connected()))
            .unwrap_or(false)
        {
            let _ = get_shell().push("Menus/WOLCustomLobby.wnd", true);
        }
        return;
    }

    if let Some(info) = get_gamespy_info() {
        if let Ok(mut info) = info.lock() {
            info.set_current_group_room(0);
        }
    }

    state.next_screen = None;
    state.button_pushed = false;
    state.is_shutting_down = false;
    state.launch_game_next = false;
    state.initial_accept_enable = false;
    state.slotlist_updates_enabled = false;

    state.parent_id = name_to_id("GameSpyGameOptionsMenu.wnd:GameSpyGameOptionsMenuParent");
    state.button_back_id = name_to_id("GameSpyGameOptionsMenu.wnd:ButtonBack");
    state.button_start_id = name_to_id("GameSpyGameOptionsMenu.wnd:ButtonStart");
    state.text_entry_chat_id = name_to_id("GameSpyGameOptionsMenu.wnd:TextEntryChat");
    state.text_entry_map_display_id = name_to_id("GameSpyGameOptionsMenu.wnd:TextEntryMapDisplay");
    state.listbox_chat_id =
        name_to_id("GameSpyGameOptionsMenu.wnd:ListboxChatWindowGameSpyGameSetup");
    state.button_emote_id = name_to_id("GameSpyGameOptionsMenu.wnd:ButtonEmote");
    state.button_select_map_id = name_to_id("GameSpyGameOptionsMenu.wnd:ButtonSelectMap");
    state.checkbox_use_stats_id = name_to_id("GameSpyGameOptionsMenu.wnd:CheckBoxUseStats");
    state.map_window_id = name_to_id("GameSpyGameOptionsMenu.wnd:MapWindow");
    state.checkbox_limit_superweapons_id =
        name_to_id("GameSpyGameOptionsMenu.wnd:CheckboxLimitSuperweapons");
    state.combo_box_starting_cash_id =
        name_to_id("GameSpyGameOptionsMenu.wnd:ComboBoxStartingCash");
    state.checkbox_limit_armies_id = name_to_id("GameSpyGameOptionsMenu.wnd:CheckBoxLimitArmies");
    state.map_select_preview_id = name_to_id("WOLMapSelectMenu.wnd:WinMapPreview");

    owner.with_manager(|manager| {
        state.parent = manager.get_window_by_id(state.parent_id);
        state.button_back = manager.get_window_by_id(state.button_back_id);
        state.button_start = manager.get_window_by_id(state.button_start_id);
        state.button_emote = manager.get_window_by_id(state.button_emote_id);
        state.button_select_map = manager.get_window_by_id(state.button_select_map_id);
        state.text_entry_chat = manager.get_window_by_id(state.text_entry_chat_id);
        state.text_entry_map_display = manager.get_window_by_id(state.text_entry_map_display_id);
        state.listbox_chat = manager.get_window_by_id(state.listbox_chat_id);
        state.map_window = manager.get_window_by_id(state.map_window_id);
        state.checkbox_use_stats = manager.get_window_by_id(state.checkbox_use_stats_id);
        state.checkbox_limit_superweapons =
            manager.get_window_by_id(state.checkbox_limit_superweapons_id);
        state.combo_box_starting_cash = manager.get_window_by_id(state.combo_box_starting_cash_id);
        state.checkbox_limit_armies = manager.get_window_by_id(state.checkbox_limit_armies_id);
    });

    if let Some(window) = state.map_window.as_ref() {
        window
            .borrow_mut()
            .set_tooltip_callback(|window, inst, mouse, _receiving_mouse| {
                map_selector_tooltip(window, inst, mouse)
            });
    }

    state.ping_images = [
        lookup_window_image("Ping03"),
        lookup_window_image("Ping02"),
        lookup_window_image("Ping01"),
    ];

    for i in 0..MAX_SLOTS {
        state.combo_box_player_ids[i] =
            name_to_id(&format!("GameSpyGameOptionsMenu.wnd:ComboBoxPlayer{}", i));
        state.static_text_player_ids[i] =
            name_to_id(&format!("GameSpyGameOptionsMenu.wnd:StaticTextPlayer{}", i));
        state.combo_box_color_ids[i] =
            name_to_id(&format!("GameSpyGameOptionsMenu.wnd:ComboBoxColor{}", i));
        state.combo_box_template_ids[i] = name_to_id(&format!(
            "GameSpyGameOptionsMenu.wnd:ComboBoxPlayerTemplate{}",
            i
        ));
        state.combo_box_team_ids[i] =
            name_to_id(&format!("GameSpyGameOptionsMenu.wnd:ComboBoxTeam{}", i));
        state.button_accept_ids[i] =
            name_to_id(&format!("GameSpyGameOptionsMenu.wnd:ButtonAccept{}", i));
        state.button_map_start_position_ids[i] = name_to_id(&format!(
            "GameSpyGameOptionsMenu.wnd:ButtonMapStartPosition{}",
            i
        ));
        state.generic_ping_ids[i] =
            name_to_id(&format!("GameSpyGameOptionsMenu.wnd:GenericPing{}", i));

        if let Some(window) =
            owner.with_manager(|manager| manager.get_window_by_id(state.combo_box_player_ids[i]))
        {
            let mut guard = window.borrow_mut();
            if let Some(combo) = guard.combo_box_mut() {
                combo.clear();
                if i == 0 && is_host() {
                    let local_name = get_gamespy_info()
                        .and_then(|info| {
                            info.lock()
                                .ok()
                                .map(|guard| guard.get_local_name().as_str().to_string())
                        })
                        .unwrap_or_else(|| GameText::fetch("GUI:Player"));
                    combo.add_item(ComboBoxItem::new(0, local_name));
                } else {
                    for state_value in [
                        SlotState::Open,
                        SlotState::Closed,
                        SlotState::EasyAI,
                        SlotState::MedAI,
                        SlotState::BrutalAI,
                    ] {
                        let label = match state_value {
                            SlotState::Open => GameText::fetch("GUI:Open"),
                            SlotState::Closed => GameText::fetch("GUI:Closed"),
                            SlotState::EasyAI => GameText::fetch("GUI:EasyAI"),
                            SlotState::MedAI => GameText::fetch("GUI:MediumAI"),
                            SlotState::BrutalAI => GameText::fetch("GUI:HardAI"),
                            _ => String::new(),
                        };
                        combo.add_item(ComboBoxItem::new(state_value as u32, label));
                    }
                }
            }
            guard.set_tooltip_callback(|window, inst, mouse, _receiving_mouse| {
                player_tooltip(window, inst, mouse, owner)
            });
        }

        if let Some(window) =
            owner.with_manager(|manager| manager.get_window_by_id(state.static_text_player_ids[i]))
        {
            window
                .borrow_mut()
                .set_tooltip_callback(|window, inst, mouse, _receiving_mouse| {
                    player_tooltip(window, inst, mouse, owner)
                });
        }

        if let Some(window) =
            owner.with_manager(|manager| manager.get_window_by_id(state.button_accept_ids[i]))
        {
            window
                .borrow_mut()
                .set_tooltip_callback(|window, inst, mouse, _receiving_mouse| {
                    game_accept_tooltip(window, inst, mouse)
                });
        }

        if let Some(window) =
            owner.with_manager(|manager| manager.get_window_by_id(state.generic_ping_ids[i]))
        {
            window
                .borrow_mut()
                .set_tooltip_callback(|window, inst, mouse, _receiving_mouse| {
                    ping_tooltip(window, inst, mouse)
                });
        }
    }

    with_gamespy_game_info_mut(|game| {
        game.init();
        game.enter_game();
    });

    for i in 0..MAX_SLOTS {
        let is_observer = with_gamespy_game_info(|game| {
            game.get_slot(i)
                .map(|slot| slot.get_player_template() == PLAYERTEMPLATE_OBSERVER)
                .unwrap_or(false)
        });
        populate_color_combo(i, &mut state, is_observer);
        populate_template_combo(i, &mut state, true);
        populate_team_combo(i, &mut state, is_observer);
    }

    let map_cache = get_map_cache_manager();
    if let Ok(mut cache) = map_cache.lock() {
        cache.update_cache();
    }

    let is_host = is_host();

    if let Some(check) = state.checkbox_limit_armies.as_ref() {
        let _ = check.borrow_mut().enable(false);
    }
    if let Some(check) = state.checkbox_use_stats.as_ref() {
        let _ = check.borrow_mut().enable(false);
    }

    if is_host {
        let mut pref = CustomMatchPreferences::new();
        with_gamespy_game_info_mut(|game| {
            if let Some(slot) = game.get_slot_mut(0) {
                slot.set_color(pref.get_preferred_color());
                slot.set_player_template(pref.get_preferred_faction());
            }
            game.set_map(pref.get_preferred_map());
            game.set_starting_cash(Money::new(pref.get_starting_cash().count_money()));
            game.set_superweapon_restriction(if pref.get_superweapon_restricted() {
                1
            } else {
                0
            });
        });
        update_slot_list(&mut state);
    } else {
        let mut pref = CustomMatchPreferences::new();
        let host_name = with_gamespy_game_info(|game| {
            game.get_slot(0)
                .map(|slot| slot.get_name().to_string())
                .unwrap_or_default()
        });
        if let Some(queue) = get_peer_message_queue() {
            if let Ok(mut queue) = queue.lock() {
                let mut req = PeerRequest::default();
                req.request_type = PeerRequestType::UtmPlayer;
                req.id = "REQ/".to_string();
                req.nick = host_name.clone();
                req.options = format!("PlayerTemplate={}", pref.get_preferred_faction());
                queue.add_request(req.clone());
                req.options = format!("Color={}", pref.get_preferred_color());
                queue.add_request(req.clone());
            }
        }
        for i in 0..MAX_SLOTS {
            if let Some(window) = owner.with_manager(|manager| {
                manager.get_window_by_id(state.combo_box_player_ids[i])
            }) {
                let _ = window.borrow_mut().enable(false);
            }
            if let Some(window) = owner.with_manager(|manager| {
                manager.get_window_by_id(state.combo_box_color_ids[i])
            }) {
                let _ = window.borrow_mut().enable(false);
            }
            if let Some(window) = owner.with_manager(|manager| {
                manager.get_window_by_id(state.combo_box_template_ids[i])
            }) {
                let _ = window.borrow_mut().enable(false);
            }
            if let Some(window) =
                owner.with_manager(|manager| manager.get_window_by_id(state.combo_box_team_ids[i]))
            {
                let _ = window.borrow_mut().enable(false);
            }
            if let Some(window) = owner.with_manager(|manager| {
                manager.get_window_by_id(state.button_map_start_position_ids[i])
            }) {
                let _ = window.borrow_mut().enable(false);
            }
        }
        if let Some(button) = state.button_start.as_ref() {
            let _ = button.borrow_mut().set_text(&GameText::fetch("GUI:Accept"));
            let _ = button.borrow_mut().enable(false);
        }
        if let Some(button) = state.button_select_map.as_ref() {
            let _ = button.borrow_mut().enable(false);
        }
        if let Some(check) = state.checkbox_limit_superweapons.as_ref() {
            let _ = check.borrow_mut().enable(false);
        }
        if let Some(combo) = state.combo_box_starting_cash.as_ref() {
            let _ = combo.borrow_mut().enable(false);
        }
    }

    let use_stats = with_gamespy_game_info(|game| game.get_use_stats() != 0);
    if use_stats {
        if let Some(check) = state.checkbox_limit_superweapons.as_ref() {
            let _ = check.borrow_mut().enable(false);
        }
        if let Some(combo) = state.combo_box_starting_cash.as_ref() {
            let _ = combo.borrow_mut().enable(false);
        }
        if let Some(check) = state.checkbox_limit_armies.as_ref() {
            let _ = check.borrow_mut().enable(false);
        }
    }

    if let Some(info) = get_gamespy_info() {
        if let Ok(mut info) = info.lock() {
            info.register_text_window(state.listbox_chat_id as u32);
        }
    }

    populate_starting_cash_combo(&mut state);
    update_map_preview(&mut state);

    if let Some(text_entry) = state.text_entry_chat.as_ref() {
        if let Some(widget) = text_entry.borrow_mut().text_entry_mut() {
            widget.set_text("");
        }
    }
    if let Some(listbox) = state.listbox_chat.as_ref() {
        if let Some(widget) = listbox.borrow_mut().list_box_mut() {
            widget.clear();
        }
    }

    state.init_done = true;
    state.raise_message_boxes = true;
    state.slotlist_updates_enabled = true;
    state.last_slotlist_time = 0;
    state.enter_time = now_ms();

    layout.hide(false);
}

pub fn wol_game_setup_menu_shutdown(layout: &WindowLayout, user_data: Option<&dyn std::any::Any>, owner: Option<&crate::gui::window_manager::WindowManagerOwner>) {
    let state_slot = game_setup_state(owner);
    let mut state = state_slot.borrow_mut();

    if let Some(info) = get_gamespy_info() {
        if let Ok(mut info) = info.lock() {
            info.unregister_text_window(state.listbox_chat_id as u32);
        }
    }

    if let Some(layout) = state.wol_map_select_layout.take() {
        owner.with_manager(|manager| manager.destroy_layout(&layout));
    }

    state.parent = None;
    state.button_emote = None;
    state.button_select_map = None;
    state.button_start = None;
    state.button_back = None;
    state.listbox_chat = None;
    state.text_entry_chat = None;
    state.text_entry_map_display = None;
    state.map_window = None;
    state.checkbox_use_stats = None;
    state.checkbox_limit_superweapons = None;
    state.combo_box_starting_cash = None;
    state.checkbox_limit_armies = None;
    state.init_done = false;
    state.slotlist_updates_enabled = false;

    state.is_shutting_down = true;

    let pop_immediate = user_data
        .and_then(|data| data.downcast_ref::<bool>().copied())
        .unwrap_or(false);
    if pop_immediate {
        layout.hide(true);
        let _ = get_shell().shutdown_complete(None, state.next_screen.is_some());
        if let Some(next) = state.next_screen.take() {
            let _ = get_shell().push(&next, false);
        }
        state.is_shutting_down = false;
        return;
    }

    get_shell().reverse_animate_window();
    raise_gs_message_box();
    owner.with_manager(|manager| manager.transition_reverse("GameSpyGameOptionsMenuFade"));
}

pub fn wol_game_setup_menu_system(
    _window: &GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    _data2: WindowMsgData,
owner: Option<&crate::gui::window_manager::WindowManagerOwner>,) -> WindowMsgHandled {
    let state_slot = game_setup_state(owner);
    let mut state = state_slot.borrow_mut();

    match msg {
        WindowMessage::Create => {
            state.button_communicator_id =
                name_to_id("GameSpyGameOptionsMenu.wnd:ButtonCommunicator");
        }
        WindowMessage::InputFocus => {
            return WindowMsgHandled::Handled;
        }
        WindowMessage::GadgetValueChanged => {
            if !state.init_done || state.button_pushed {
                return WindowMsgHandled::Handled;
            }
            let control_id = data1 as i32;

            if control_id == state.combo_box_starting_cash_id {
                handle_starting_cash_selection(&mut state);
                return WindowMsgHandled::Handled;
            }
            if control_id == state.checkbox_limit_superweapons_id {
                handle_limit_superweapons_click(&mut state);
                return WindowMsgHandled::Handled;
            }

            for i in 0..MAX_SLOTS {
                if control_id == state.combo_box_color_ids[i] {
                    handle_color_selection(&mut state, i);
                    return WindowMsgHandled::Handled;
                }
                if control_id == state.combo_box_template_ids[i] {
                    handle_template_selection(&mut state, i);
                    return WindowMsgHandled::Handled;
                }
                if control_id == state.combo_box_team_ids[i] {
                    handle_team_selection(&mut state, i);
                    return WindowMsgHandled::Handled;
                }
                if control_id == state.combo_box_player_ids[i] {
                    if !is_host() {
                        continue;
                    }
                    let pos = combo_box_selected_index(&owner.with_manager(|manager| {
                        manager.get_window_by_id(state.combo_box_player_ids[i])
                    }))
                    .unwrap_or(0) as i32;
                    if pos >= 0 && pos != SlotState::Player as i32 {
                        with_gamespy_game_info_mut(|game| {
                            if let Some(slot) = game.get_slot_mut(i) {
                                slot.set_state(
                                    slot_state_from_int(pos),
                                    slot.get_name().to_string(),
                                    slot.get_ip(),
                                );
                                game.reset_accepted();
                            }
                        });
                        push_gamespy_game_options();
                        update_slot_list(&mut state);
                    }
                    return WindowMsgHandled::Handled;
                }
            }
        }
        WindowMessage::GadgetSelected => {
            if state.button_pushed {
                return WindowMsgHandled::Handled;
            }
            let control_id = data1 as i32;
            if control_id == state.button_back_id {
                state.button_pushed = true;
                if let Some(info) = get_gamespy_info() {
                    if let Ok(mut info) = info.lock() {
                        info.leave_staging_room();
                    }
                }
                state.next_screen = Some("Menus/WOLCustomLobby.wnd".to_string());
                let _ = get_shell().pop();
                return WindowMsgHandled::Handled;
            }
            if control_id == state.button_communicator_id {
                toggle_overlay(GameSpyOverlayType::Buddy);
                return WindowMsgHandled::Handled;
            }
            if control_id == state.button_emote_id {
                if let Some(entry) = state.text_entry_chat.as_ref() {
                    if let Some(widget) = entry.borrow_mut().text_entry_mut() {
                        let text = widget.text().trim().to_string();
                        widget.set_text("");
                        if !text.is_empty() {
                            if let Some(slot) = get_gamespy_info() {
                                if let Ok(mut info) = slot.lock() {
                                    info.send_chat(text, false, None);
                                }
                            }
                        }
                    }
                }
                return WindowMsgHandled::Handled;
            }
            if control_id == state.button_select_map_id {
                let layout = owner.with_manager(|manager| {
                    manager
                        .create_layout_with_windows("Menus/WOLMapSelectMenu.wnd")
                        .ok()
                });
                if let Some((layout, _)) = layout {
                    layout.borrow().run_init(None);
                    layout.borrow_mut().hide_without_manager_side_effects(false);
                    layout.borrow_mut().bring_forward();
                    state.wol_map_select_layout = Some(layout);
                }
                return WindowMsgHandled::Handled;
            }
            if control_id == state.button_start_id {
                if is_host() {
                    start_pressed(&mut state);
                } else {
                    with_gamespy_game_info_mut(|game| {
                        if let Some(slot) =
                            game.get_slot_mut(game.get_local_slot_num().max(0) as usize)
                        {
                            slot.set_accept();
                        }
                    });
                    let host_name = with_gamespy_game_info(|game| {
                        game.get_slot(0)
                            .map(|slot| slot.get_name().to_string())
                            .unwrap_or_default()
                    });
                    if let Some(queue) = get_peer_message_queue() {
                        if let Ok(mut queue) = queue.lock() {
                            let mut req = PeerRequest::default();
                            req.request_type = PeerRequestType::UtmPlayer;
                            req.id = "accept".to_string();
                            req.nick = host_name;
                            req.options = "true".to_string();
                            queue.add_request(req);
                        }
                    }
                    update_slot_list(&mut state);
                }
                return WindowMsgHandled::Handled;
            }
            for i in 0..MAX_SLOTS {
                if control_id == state.button_map_start_position_ids[i] {
                    let game = with_gamespy_game_info(|game| game.clone());
                    let mut player_idx = None;
                    for j in 0..MAX_SLOTS {
                        if let Some(slot) = game.get_slot(j) {
                            if slot.get_start_pos() == i as i32 {
                                player_idx = Some(j);
                                break;
                            }
                        }
                    }
                    if let Some(player_idx) = player_idx {
                        let slot = game.get_slot(player_idx);
                        let can_move = player_idx as i32 == game.get_local_slot_num()
                            || (is_host() && slot.map(|s| s.is_ai()).unwrap_or(false));
                        if can_move {
                            if let Some(next) = next_selectable_player(&game, player_idx + 1) {
                                handle_start_position_selection(&mut state, player_idx, -1);
                                handle_start_position_selection(&mut state, next, i as i32);
                            }
                        }
                    } else {
                        let next_player = next_selectable_player(&game, 0)
                            .unwrap_or_else(|| first_selectable_player(&game));
                        handle_start_position_selection(&mut state, next_player, i as i32);
                    }
                    return WindowMsgHandled::Handled;
                }
            }
        }
        WindowMessage::GadgetRightClick => {
            if state.button_pushed {
                return WindowMsgHandled::Handled;
            }
            let control_id = data1 as i32;
            for i in 0..MAX_SLOTS {
                if control_id == state.button_map_start_position_ids[i] {
                    let game = with_gamespy_game_info(|game| game.clone());
                    let mut player_idx = None;
                    for j in 0..MAX_SLOTS {
                        if let Some(slot) = game.get_slot(j) {
                            if slot.get_start_pos() == i as i32 {
                                player_idx = Some(j);
                                break;
                            }
                        }
                    }
                    if let Some(player_idx) = player_idx {
                        let slot = game.get_slot(player_idx);
                        let can_move = player_idx as i32 == game.get_local_slot_num()
                            || (is_host() && slot.map(|s| s.is_ai()).unwrap_or(false));
                        if can_move {
                            handle_start_position_selection(&mut state, player_idx, -1);
                        }
                    }
                    return WindowMsgHandled::Handled;
                }
            }
        }
        WindowMessage::GadgetEditDone => {
            let control_id = data1 as i32;
            if control_id == state.text_entry_chat_id {
                if let Some(entry) = state.text_entry_chat.as_ref() {
                    if let Some(widget) = entry.borrow_mut().text_entry_mut() {
                        let text = widget.text().trim().to_string();
                        widget.set_text("");
                        if !text.is_empty() {
                            if !handle_slash_command(&text) {
                                if let Some(slot) = get_gamespy_info() {
                                    if let Ok(mut info) = slot.lock() {
                                        info.send_chat(text, false, None);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }

    WindowMsgHandled::Handled
}

pub fn wol_game_setup_menu_input(
    _window: &GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
) -> WindowMsgHandled {
    // C++ WOLGameSetupMenu.cpp:2419-2464 — KEY_ESC block is commented out; live path is MSG_IGNORED.
    let _ = (msg, data1, data2);
    WindowMsgHandled::Ignored
}
