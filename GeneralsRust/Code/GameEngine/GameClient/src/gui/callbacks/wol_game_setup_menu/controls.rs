//! Combo population, slot/options display, and control selection handlers for `WOLGameSetupMenu.cpp`.

use super::*;

pub(super) fn populate_color_combo(index: usize, state: &mut WolGameSetupState, is_observer: bool) {
    let Some(window) =
        owner.with_manager(|manager| manager.get_window_by_id(state.combo_box_color_ids[index]))
    else {
        return;
    };
    let mut guard = window.borrow_mut();
    let Some(combo) = guard.combo_box_mut() else {
        return;
    };

    let num_colors = with_multiplayer_settings(|settings| settings.get_num_colors());
    let mut available = vec![true; num_colors.max(0) as usize];
    with_gamespy_game_info(|game| {
        for i in 0..MAX_SLOTS {
            if i == index {
                continue;
            }
            if let Some(slot) = game.get_slot(i) {
                let color = slot.get_color();
                if color >= 0 && (color as usize) < available.len() {
                    available[color as usize] = false;
                }
            }
        }
    });

    let was_observer = combo.items().len() == 1;
    combo.clear();

    let random_label = if is_observer {
        GameText::fetch("GUI:None")
    } else {
        GameText::fetch("GUI:???")
    };
    combo.add_item(ComboBoxItem::new(u32::MAX, random_label).with_data(-1));

    if is_observer {
        let _ = combo.select_index(0);
        return;
    }

    with_multiplayer_settings(|settings| {
        for (idx, def) in settings.color_definitions.iter().enumerate() {
            if idx < available.len() && !available[idx] {
                continue;
            }
            let tooltip = def.get_tooltip_name().as_str();
            let label = GameText::fetch(tooltip);
            let text = if label.starts_with("GUI:") {
                def.name.as_str().to_string()
            } else {
                label
            };
            combo.add_item(ComboBoxItem::new(idx as u32, text).with_data(idx as i32));
        }
    });

    if was_observer {
        let _ = combo.select_index(0);
    }
}

pub(super) fn populate_template_combo(index: usize, state: &mut WolGameSetupState, allow_observers: bool) {
    let Some(window) = owner.with_manager(|manager| {
        manager.get_window_by_id(state.combo_box_template_ids[index])
    }) else {
        return;
    };
    let mut guard = window.borrow_mut();
    let Some(combo) = guard.combo_box_mut() else {
        return;
    };
    combo.clear();

    combo.add_item(
        ComboBoxItem::new(PLAYERTEMPLATE_RANDOM as u32, GameText::fetch("GUI:Random"))
            .with_data(PLAYERTEMPLATE_RANDOM),
    );

    let store = get_player_template_store();
    let mut seen_sides = HashSet::new();
    let old_factions_only = with_gamespy_game_info(|game| game.old_factions_only());

    for idx in 0..store.get_player_template_count() {
        let Some(template) = store.get_nth_player_template_signed(idx) else {
            continue;
        };
        if template.starting_building.is_empty() {
            continue;
        }
        if old_factions_only && !template.old_faction {
            continue;
        }
        if !challenge_general_starts_enabled(template.name.as_str()) {
            continue;
        }
        let side_key = format!("SIDE:{}", template.side.as_str());
        if seen_sides.contains(&side_key) {
            continue;
        }
        seen_sides.insert(side_key.clone());
        let label = GameText::fetch(&side_key);
        combo.add_item(ComboBoxItem::new(idx as u32, label).with_data(idx as i32));
    }

    if allow_observers {
        combo.add_item(
            ComboBoxItem::new(
                PLAYERTEMPLATE_OBSERVER as u32,
                GameText::fetch("GUI:Observer"),
            )
            .with_data(PLAYERTEMPLATE_OBSERVER),
        );
    }

    let _ = combo.select_index(0);
}

pub(super) fn populate_team_combo(index: usize, state: &mut WolGameSetupState, is_observer: bool) {
    let Some(window) =
        owner.with_manager(|manager| manager.get_window_by_id(state.combo_box_team_ids[index]))
    else {
        return;
    };
    let mut guard = window.borrow_mut();
    let Some(combo) = guard.combo_box_mut() else {
        return;
    };
    combo.clear();

    combo.add_item(ComboBoxItem::new(0, GameText::fetch("Team:0")).with_data(-1));
    if is_observer {
        let _ = combo.select_index(0);
        return;
    }
    for i in 0..(MAX_SLOTS / 2) {
        let team_key = format!("Team:{}", i + 1);
        let label = GameText::fetch(&team_key);
        combo.add_item(ComboBoxItem::new((i + 1) as u32, label).with_data(i as i32));
    }
    let _ = combo.select_index(0);
}

pub(super) fn populate_starting_cash_combo(state: &mut WolGameSetupState) {
    let Some(combo_window) = state.combo_box_starting_cash.as_ref() else {
        return;
    };
    let mut guard = combo_window.borrow_mut();
    let Some(combo) = guard.combo_box_mut() else {
        return;
    };
    combo.clear();

    let current_cash = with_gamespy_game_info(|info| info.get_starting_cash().count_money());
    let mut selected_index = None;

    with_multiplayer_settings(|settings| {
        for (idx, entry) in settings.starting_money_choices.iter().enumerate() {
            let label = GameText::fetch("GUI:StartingMoneyFormat")
                .replace("%d", &entry.money.count_money().to_string());
            combo.add_item(
                ComboBoxItem::new(idx as u32, label).with_data(entry.money.count_money() as i32),
            );
            if entry.money.count_money() == current_cash {
                selected_index = Some(idx);
            }
        }
    });

    if let Some(index) = selected_index {
        let _ = combo.select_index(index);
    }
}

fn enable_accept_controls(state: &mut WolGameSetupState, enabled: bool, slot_num: Option<usize>) {
    let slot_num = slot_num.unwrap_or_else(|| {
        with_gamespy_game_info(|info| info.get_local_slot_num().max(0) as usize)
    });
    let info = with_gamespy_game_info(|info| info.clone());
    let Some(slot) = info.get_slot(slot_num) else {
        return;
    };
    let is_observer = slot.get_player_template() == PLAYERTEMPLATE_OBSERVER;

    if !is_host() {
        if let Some(button_start) = state.button_start.as_ref() {
            let _ = button_start.borrow_mut().enable(enabled);
        }
    }

    for id in [
        state.combo_box_color_ids[slot_num],
        state.combo_box_team_ids[slot_num],
    ] {
        if let Some(window) = owner.with_manager(|manager| manager.get_window_by_id(id)) {
            let mut guard = window.borrow_mut();
            let _ = guard.enable(enabled && !is_observer);
        }
    }

    if let Some(window) = owner.with_manager(|manager| {
        manager.get_window_by_id(state.combo_box_template_ids[slot_num])
    }) {
        let _ = window.borrow_mut().enable(enabled);
    }

    let mut can_choose_start = !is_observer;
    if is_host() {
        for i in 0..MAX_SLOTS {
            if info.get_slot(i).map(|slot| slot.is_ai()).unwrap_or(false) {
                can_choose_start = true;
                break;
            }
        }
    }

    if slot_num as i32 == info.get_local_slot_num() {
        let can_enable = if slot.has_map() { enabled } else { enabled };
        for id in state.button_map_start_position_ids {
            if let Some(window) = owner.with_manager(|manager| manager.get_window_by_id(id)) {
                let _ = window.borrow_mut().enable(can_enable && can_choose_start);
            }
        }
    }
}

pub(super) fn update_slot_list(state: &mut WolGameSetupState) {
    if !state.slotlist_updates_enabled {
        return;
    }
    let game = with_gamespy_game_info(|info| info.clone());
    if !game.is_in_game() {
        return;
    }

    for i in 0..MAX_SLOTS {
        let slot = match game.get_slot(i) {
            Some(slot) => slot.clone(),
            None => continue,
        };

        if is_host() && slot.is_ai() {
            enable_accept_controls(state, true, Some(i));
        } else if i as i32 == game.get_local_slot_num() {
            if slot.is_accepted() && !is_host() {
                enable_accept_controls(state, false, None);
            } else {
                enable_accept_controls(state, true, None);
            }
        } else if is_host() {
            enable_accept_controls(state, false, Some(i));
        }

        if let Some(combo) =
            owner.with_manager(|manager| manager.get_window_by_id(state.combo_box_player_ids[i]))
        {
            let mut guard = combo.borrow_mut();
            if let Some(widget) = guard.combo_box_mut() {
                if slot.is_human() {
                    widget.set_text(slot.get_name());
                } else {
                    let _ = widget.select_item(slot.get_state() as u32);
                }
            }
        }

        if let Some(button) =
            owner.with_manager(|manager| manager.get_window_by_id(state.button_accept_ids[i]))
        {
            let mut guard = button.borrow_mut();
            if slot.is_human() {
                if i != 0 {
                    let _ = guard.hide(false);
                    let _ = guard.enable(slot.is_accepted());
                }
            } else {
                let _ = guard.hide(true);
            }
        }

        if !is_host() {
            if let Some(combo) = owner.with_manager(|manager| {
                manager.get_window_by_id(state.combo_box_player_ids[i])
            }) {
                let _ = combo.borrow_mut().enable(false);
            }
        }

        populate_color_combo(
            i,
            state,
            slot.get_player_template() == PLAYERTEMPLATE_OBSERVER,
        );
        if let Some(window) =
            owner.with_manager(|manager| manager.get_window_by_id(state.combo_box_color_ids[i]))
        {
            set_combo_box_selected_by_data(&Some(window), slot.get_color());
        }
        if let Some(window) =
            owner.with_manager(|manager| manager.get_window_by_id(state.combo_box_team_ids[i]))
        {
            set_combo_box_selected_by_data(&Some(window), slot.get_team_number());
        }
        if let Some(window) =
            owner.with_manager(|manager| manager.get_window_by_id(state.combo_box_template_ids[i]))
        {
            set_combo_box_selected_by_data(&Some(window), slot.get_player_template());
        }
    }

    update_map_preview(state);
    display_game_options(state);

    for i in 0..MAX_SLOTS {
        let Some(slot) = game.get_slot(i) else {
            continue;
        };
        if let Some(ping_window) =
            owner.with_manager(|manager| manager.get_window_by_id(state.generic_ping_ids[i]))
        {
            let mut guard = ping_window.borrow_mut();
            if slot.is_human() {
                if let Some(image) = state.ping_images[0].clone() {
                    let _ = guard.set_enabled_image(0, image);
                }
                let _ = guard.hide(false);
            } else {
                let _ = guard.hide(true);
            }
        }
    }
}

fn display_game_options(state: &mut WolGameSetupState) {
    let game = with_gamespy_game_info(|game| game.clone());

    if let Some(window) = state.checkbox_use_stats.as_ref() {
        let is_using_stats = game.get_use_stats() != 0;
        let mut guard = window.borrow_mut();
        let was_checked = guard
            .widget()
            .and_then(|widget| match widget {
                crate::gui::WindowWidget::CheckBox(check) => Some(check.is_checked()),
                _ => None,
            })
            .unwrap_or(false);
        if was_checked != is_using_stats {
            let _ = guard.gadget_check_box_set_checked(is_using_stats);
        }
        let tooltip = if is_using_stats {
            "TOOLTIP:UseStatsOn"
        } else {
            "TOOLTIP:UseStatsOff"
        };
        guard.set_tooltip(&GameText::fetch(tooltip));
    }

    if let Some(window) = state.checkbox_limit_armies.as_ref() {
        let old_factions_only = game.old_factions_only();
        let mut guard = window.borrow_mut();
        let was_checked = guard
            .widget()
            .and_then(|widget| match widget {
                crate::gui::WindowWidget::CheckBox(check) => Some(check.is_checked()),
                _ => None,
            })
            .unwrap_or(false);
        if was_checked != old_factions_only {
            let _ = guard.gadget_check_box_set_checked(old_factions_only);
            drop(guard);
            for i in 0..MAX_SLOTS {
                populate_template_combo(i, state, true);
                handle_template_selection(state, i);
            }
        }
    }

    if let Some(window) = state.checkbox_limit_superweapons.as_ref() {
        let limit = game.get_superweapon_restriction() != 0;
        let mut guard = window.borrow_mut();
        let was_checked = guard
            .widget()
            .and_then(|widget| match widget {
                crate::gui::WindowWidget::CheckBox(check) => Some(check.is_checked()),
                _ => None,
            })
            .unwrap_or(false);
        if was_checked != limit {
            let _ = guard.gadget_check_box_set_checked(limit);
        }
    }

    if let Some(window) = state.combo_box_starting_cash.as_ref() {
        let mut guard = window.borrow_mut();
        if let Some(combo) = guard.combo_box_mut() {
            let current = game.get_starting_cash().count_money() as i32;
            if let Some(index) = combo
                .items()
                .iter()
                .position(|item| combo_item_data_eq(item.data, current))
            {
                if combo.selected_index() != Some(index) {
                    let _ = combo.select_index(index);
                }
            }
        }
    }
}

pub(super) fn handle_color_selection(state: &mut WolGameSetupState, index: usize) {
    let combo =
        owner.with_manager(|manager| manager.get_window_by_id(state.combo_box_color_ids[index]));
    let Some(combo) = combo else {
        return;
    };
    let color = {
        let mut guard = combo.borrow_mut();
        let Some(combo) = guard.combo_box_mut() else {
            return;
        };
        combo.selected_item_data().unwrap_or(-1)
    };

    with_gamespy_game_info_mut(|game| {
        let current = game.get_slot(index).map(|slot| slot.get_color());
        if current == Some(color) {
            return;
        }
        if color >= -1 {
            if color != -1 && game.is_color_taken(color, index as i32) {
                return;
            }
            if let Some(slot) = game.get_slot_mut(index) {
                slot.set_color(color);
            }
        }
    });

    if is_host() {
        push_gamespy_game_options();
        update_slot_list(state);
    } else {
        let host_name = with_gamespy_game_info(|game| {
            game.get_slot(0)
                .map(|slot| slot.get_name().to_string())
                .unwrap_or_default()
        });
        let local_name = get_gamespy_info()
            .and_then(|info| {
                info.lock()
                    .ok()
                    .map(|guard| guard.get_local_name().as_str().to_string())
            })
            .unwrap_or_default();
        if with_gamespy_game_info(|game| {
            game.get_slot(index)
                .map(|slot| slot.get_name() == local_name)
                .unwrap_or(false)
        }) {
            let mut req = PeerRequest::default();
            req.request_type = PeerRequestType::UtmPlayer;
            req.id = "REQ/".to_string();
            req.nick = host_name;
            req.options = format!("Color={}", color);
            if let Some(queue) = get_peer_message_queue() {
                if let Ok(mut queue) = queue.lock() {
                    queue.add_request(req);
                }
            }
        }
    }
}

pub(super) fn handle_template_selection(state: &mut WolGameSetupState, index: usize) {
    let combo = owner.with_manager(|manager| {
        manager.get_window_by_id(state.combo_box_template_ids[index])
    });
    let Some(combo) = combo else {
        return;
    };
    let template = {
        let mut guard = combo.borrow_mut();
        let Some(combo) = guard.combo_box_mut() else {
            return;
        };
        combo.selected_item_data().unwrap_or(PLAYERTEMPLATE_RANDOM)
    };

    let old_template = with_gamespy_game_info(|game| {
        game.get_slot(index)
            .map(|slot| slot.get_player_template())
            .unwrap_or(PLAYERTEMPLATE_RANDOM)
    });
    if template == old_template {
        return;
    }

    with_gamespy_game_info_mut(|game| {
        if let Some(slot) = game.get_slot_mut(index) {
            slot.set_player_template(template);
            if old_template == PLAYERTEMPLATE_OBSERVER || template == PLAYERTEMPLATE_OBSERVER {
                slot.set_start_pos(-1);
                slot.set_team_number(-1);
            }
        }
        game.reset_accepted();
    });

    if is_host() {
        push_gamespy_game_options();
        update_slot_list(state);
    } else {
        let host_name = with_gamespy_game_info(|game| {
            game.get_slot(0)
                .map(|slot| slot.get_name().to_string())
                .unwrap_or_default()
        });
        let mut req = PeerRequest::default();
        req.request_type = PeerRequestType::UtmPlayer;
        req.id = "REQ/".to_string();
        req.nick = host_name;
        req.options = format!("PlayerTemplate={}", template);
        if let Some(queue) = get_peer_message_queue() {
            if let Ok(mut queue) = queue.lock() {
                queue.add_request(req);
            }
        }
    }
}

pub(super) fn handle_team_selection(state: &mut WolGameSetupState, index: usize) {
    let combo =
        owner.with_manager(|manager| manager.get_window_by_id(state.combo_box_team_ids[index]));
    let Some(combo) = combo else {
        return;
    };
    let team = {
        let mut guard = combo.borrow_mut();
        let Some(combo) = guard.combo_box_mut() else {
            return;
        };
        combo.selected_item_data().unwrap_or(-1)
    };

    with_gamespy_game_info_mut(|game| {
        if let Some(slot) = game.get_slot_mut(index) {
            if team != slot.get_team_number() {
                slot.set_team_number(team);
                game.reset_accepted();
            }
        }
    });

    if is_host() {
        push_gamespy_game_options();
        update_slot_list(state);
    } else {
        let host_name = with_gamespy_game_info(|game| {
            game.get_slot(0)
                .map(|slot| slot.get_name().to_string())
                .unwrap_or_default()
        });
        let mut req = PeerRequest::default();
        req.request_type = PeerRequestType::UtmPlayer;
        req.id = "REQ/".to_string();
        req.nick = host_name;
        req.options = format!("Team={}", team);
        if let Some(queue) = get_peer_message_queue() {
            if let Ok(mut queue) = queue.lock() {
                queue.add_request(req);
            }
        }
    }
}

pub(super) fn handle_start_position_selection(state: &mut WolGameSetupState, player: usize, start_pos: i32) {
    with_gamespy_game_info_mut(|game| {
        let current = game.get_slot(player).map(|slot| slot.get_start_pos());
        if current == Some(start_pos) {
            return;
        }
        if start_pos >= 0 && game.is_start_position_taken(start_pos, player as i32) {
            return;
        }
        if let Some(slot) = game.get_slot_mut(player) {
            slot.set_start_pos(start_pos);
        }
        game.reset_accepted();
    });

    if is_host() {
        push_gamespy_game_options();
        update_slot_list(state);
    } else {
        if state.slotlist_updates_enabled {
            let host_name = with_gamespy_game_info(|game| {
                game.get_slot(0)
                    .map(|slot| slot.get_name().to_string())
                    .unwrap_or_default()
            });
            let mut req = PeerRequest::default();
            req.request_type = PeerRequestType::UtmPlayer;
            req.id = "REQ/".to_string();
            req.nick = host_name;
            req.options = format!("StartPos={}", start_pos);
            if let Some(queue) = get_peer_message_queue() {
                if let Ok(mut queue) = queue.lock() {
                    queue.add_request(req);
                }
            }
        }
    }
}

pub(super) fn handle_starting_cash_selection(state: &mut WolGameSetupState) {
    let Some(combo) = state.combo_box_starting_cash.as_ref() else {
        return;
    };
    let selected = {
        let mut guard = combo.borrow_mut();
        let Some(combo) = guard.combo_box_mut() else {
            return;
        };
        combo.selected_item_data().unwrap_or(0).max(0) as u32
    };

    with_gamespy_game_info_mut(|game| {
        game.set_starting_cash(Money::new(selected));
        game.reset_accepted();
    });

    if is_host() {
        push_gamespy_game_options();
        update_slot_list(state);
    }
}

pub(super) fn handle_limit_superweapons_click(state: &mut WolGameSetupState) {
    let Some(window) = state.checkbox_limit_superweapons.as_ref() else {
        return;
    };
    let is_checked = window
        .borrow()
        .widget()
        .and_then(|widget| match widget {
            crate::gui::WindowWidget::CheckBox(check) => Some(check.is_checked()),
            _ => None,
        })
        .unwrap_or(false);

    with_gamespy_game_info_mut(|game| {
        game.set_superweapon_restriction(if is_checked { 1 } else { 0 });
        game.reset_accepted();
    });

    if is_host() {
        push_gamespy_game_options();
        update_slot_list(state);
    }
}
