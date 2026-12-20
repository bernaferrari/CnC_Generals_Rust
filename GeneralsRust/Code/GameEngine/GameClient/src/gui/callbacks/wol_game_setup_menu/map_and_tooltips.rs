//! Map preview, start-position markers, and tooltip callbacks for `WOLGameSetupMenu.cpp`.

use super::*;

fn map_start_waypoint_name(index: usize) -> String {
    format!("Player_{}_Start", index + 1)
}

fn position_start_buttons(state: &mut WolGameSetupState, meta: Option<&MapMetaData>) {
    let Some(map_window) = state.map_window.as_ref() else {
        return;
    };
    let map_guard = map_window.borrow();
    let (map_x, map_y) = map_guard.get_screen_position();
    let (map_w, map_h) = map_guard.get_size();

    let extent = meta.map(|meta| meta.extent).unwrap_or_default();
    let (ul, lr) = find_draw_positions(map_x, map_y, map_w, map_h, extent);
    let extent_width = (extent.hi.x - extent.lo.x).max(1.0);
    let extent_height = (extent.hi.y - extent.lo.y).max(1.0);

    for i in 0..MAX_SLOTS {
        let Some(button) = owner.with_manager(|manager| {
            manager.get_window_by_id(state.button_map_start_position_ids[i])
        }) else {
            continue;
        };
        let mut button_guard = button.borrow_mut();
        let waypoint = meta.and_then(|meta| meta.get_waypoint(&map_start_waypoint_name(i)));
        if let Some(coord) = waypoint {
            let ratio_x = (coord.x - extent.lo.x) / extent_width;
            let ratio_y = (extent.hi.y - coord.y) / extent_height;
            let draw_x = ul.x as f32 + (lr.x - ul.x) as f32 * ratio_x;
            let draw_y = ul.y as f32 + (lr.y - ul.y) as f32 * ratio_y;
            let (btn_w, btn_h) = button_guard.get_size();
            let new_x = draw_x.round() as i32 - btn_w / 2 - map_x;
            let new_y = draw_y.round() as i32 - btn_h / 2 - map_y;
            let _ = button_guard.set_position(new_x, new_y);
            let _ = button_guard.hide(false);
            let _ = button_guard.enable(true);
        } else {
            let _ = button_guard.hide(true);
            let _ = button_guard.enable(false);
        }
    }
}

fn update_map_start_spots(state: &mut WolGameSetupState, meta: Option<&MapMetaData>) {
    for button_id in state.button_map_start_position_ids {
        if let Some(button) = owner.with_manager(|manager| manager.get_window_by_id(button_id)) {
            let mut guard = button.borrow_mut();
            let _ = guard.set_text("");
            guard.set_tooltip(&GameText::fetch("TOOLTIP:StartPosition"));
        }
    }

    let Some(meta) = meta else {
        return;
    };
    let max_players = meta.num_players.max(0) as i32;
    with_gamespy_game_info(|info| {
        for i in 0..MAX_SLOTS {
            if let Some(slot) = info.get_slot(i) {
                let pos = slot.get_start_pos();
                if pos >= 0
                    && pos < max_players
                    && slot.get_player_template() > PLAYERTEMPLATE_OBSERVER
                {
                    let button_id = state.button_map_start_position_ids[pos as usize];
                    if let Some(button) =
                        owner.with_manager(|manager| manager.get_window_by_id(button_id))
                    {
                        let mut guard = button.borrow_mut();
                        let number_key = format!("NUMBER:{}", i + 1);
                        let label = GameText::fetch(&number_key);
                        let _ = guard.set_text(&label);
                        let tooltip = GameText::fetch("TOOLTIP:StartPositionN")
                            .replace("%d", &(i + 1).to_string());
                        guard.set_tooltip(&tooltip);
                    }
                }
            }
        }
    });
}

fn map_display_name(map_name: &str, meta: Option<&MapMetaData>) -> String {
    if let Some(meta) = meta {
        if !meta.display_name.is_empty() {
            return meta.display_name.as_str().to_string();
        }
    }
    map_name
        .rsplit('\\')
        .next()
        .unwrap_or(map_name)
        .rsplit('/')
        .next()
        .unwrap_or(map_name)
        .trim_end_matches(".map")
        .to_string()
}

pub(super) fn update_map_preview(state: &mut WolGameSetupState) {
    let map_name = with_gamespy_game_info(|info| info.get_map().to_string());
    if map_name.is_empty() {
        return;
    }
    let preview_name = get_map_preview_image(&map_name).unwrap_or_default();
    set_window_image(&state.map_window, &preview_name);
    let cache = get_map_cache_manager();
    let cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    let meta = cache_guard.find_map(&map_name);
    position_start_buttons(state, meta.as_ref());
    update_map_start_spots(state, meta.as_ref());
    if let Some(text_entry) = state.text_entry_map_display.as_ref() {
        if let Some(widget) = text_entry.borrow_mut().static_text_mut() {
            let label = map_display_name(&map_name, meta.as_ref());
            widget.set_text(label);
        }
    }
}

fn get_additional_disconnects_from_user_file(profile_id: i32) -> i32 {
    let additional = crate::gui::callbacks::online_callback_support::with_gamespy_info(|info| {
        if info.get_local_profile_id() != profile_id {
            0
        } else {
            info.get_additional_disconnects()
        }
    })
    .unwrap_or(0);
    if additional > 0 {
        let _ = crate::gui::callbacks::online_callback_support::with_gamespy_info_mut(|info| {
            info.clear_additional_disconnects();
        });
    }
    additional
}

pub(super) fn player_tooltip(window: &GameWindow, _inst: &WindowInstanceData, _mouse: u32, owner: Option<&crate::gui::window_manager::WindowManagerOwner>) {
    let state_slot = game_setup_state(owner);
    let state = state_slot.borrow_mut();
    let window_id = window.get_id() as i32;
    let mut slot_idx = None;
    for i in 0..MAX_SLOTS {
        if window_id == state.combo_box_player_ids[i]
            || window_id == state.static_text_player_ids[i]
        {
            slot_idx = Some(i);
            break;
        }
    }
    let Some(slot_idx) = slot_idx else {
        return;
    };

    let game = with_gamespy_game_info(|game| game.clone());
    let Some(slot) = game.get_slot(slot_idx) else {
        return;
    };
    if !slot.is_human() {
        return;
    }

    let name = slot.get_name().to_string();
    let lower = name.to_lowercase();
    let Some((profile_id, is_buddy)) =
        crate::gui::callbacks::online_callback_support::with_gamespy_info(|info| {
            let player = info.get_player_info_map().get(&lower)?;
            Some((
                player.profile_id,
                info.get_buddy_map().contains_key(&player.profile_id),
            ))
        })
        .flatten()
    else {
        return;
    };

    let stats = get_ps_message_queue()
        .and_then(|queue| {
            queue
                .lock()
                .ok()
                .map(|queue| queue.find_player_stats_by_id(profile_id))
        })
        .unwrap_or_default();

    if stats.id == 0 {
        set_window_tooltip(window, &name);
        return;
    }

    let is_local = game.get_local_slot_num() == slot_idx as i32;
    let locale_key = format!("WOL:Locale{:02}", stats.locale);
    let locale = GameText::fetch(&locale_key);

    let total_wins: i32 = stats.wins.values().map(|v| *v as i32).sum();
    let total_losses: i32 = stats.losses.values().map(|v| *v as i32).sum();
    let mut total_discons: i32 = stats.discons.values().map(|v| *v as i32).sum();
    total_discons += stats.desyncs.values().map(|v| *v as i32).sum::<i32>();
    total_discons += get_additional_disconnects_from_user_file(profile_id);

    let mut favorite_side = GameText::fetch("GUI:None");
    let mut num_games = 0;
    let mut favorite = 0;
    for (key, value) in stats.games.iter() {
        if *value as i32 >= num_games {
            num_games = *value as i32;
            favorite = *key;
        }
    }
    if num_games == 0 {
        favorite_side = GameText::fetch("GUI:None");
    } else if stats.games_as_random >= num_games {
        favorite_side = GameText::fetch("GUI:Random");
    } else {
        let store = get_player_template_store();
        if let Some(template) = store.get_nth_player_template_signed(favorite) {
            let side_key = format!("SIDE:{}", template.side.as_str());
            favorite_side = GameText::fetch(&side_key);
        }
    }

    let base = GameText::fetch("TOOLTIP:StagingPlayerInfo");
    let player_info = base
        .replace("%1", &locale)
        .replace("%2", "0")
        .replace("%3", &total_wins.to_string())
        .replace("%4", &total_losses.to_string())
        .replace("%5", &total_discons.to_string())
        .replace("%6", &favorite_side);

    let mut tooltip = if is_local {
        GameText::fetch("TOOLTIP:LocalPlayer").replace("%s", &name)
    } else if is_buddy {
        GameText::fetch("TOOLTIP:BuddyPlayer").replace("%s", &name)
    } else if profile_id != 0 {
        GameText::fetch("TOOLTIP:ProfiledPlayer").replace("%s", &name)
    } else {
        GameText::fetch("TOOLTIP:GenericPlayer").replace("%s", &name)
    };

    tooltip.push_str(&player_info);
    set_window_tooltip(window, &tooltip);
}

pub(super) fn game_accept_tooltip(window: &GameWindow, _inst: &WindowInstanceData, mouse: u32) {
    let x = (mouse & 0xFFFF) as i16 as i32;
    let y = (mouse >> 16) as i16 as i32;
    let (win_x, win_y) = window.get_screen_position();
    let (win_w, win_h) = window.get_size();
    if x > win_x && x < win_x + win_w && y > win_y && y < win_y + win_h {
        set_window_tooltip(window, &GameText::fetch("TOOLTIP:GameAcceptance"));
    }
}

pub(super) fn ping_tooltip(window: &GameWindow, _inst: &WindowInstanceData, mouse: u32) {
    let x = (mouse & 0xFFFF) as i16 as i32;
    let y = (mouse >> 16) as i16 as i32;
    let (win_x, win_y) = window.get_screen_position();
    let (win_w, win_h) = window.get_size();
    if x > win_x && x < win_x + win_w && y > win_y && y < win_y + win_h {
        set_window_tooltip(window, &GameText::fetch("TOOLTIP:ConnectionSpeed"));
    }
}

pub(super) fn map_selector_tooltip(window: &GameWindow, _inst: &WindowInstanceData, mouse: u32) {
    let x = (mouse & 0xFFFF) as i16 as i32;
    let y = (mouse >> 16) as i16 as i32;
    let (pixel_x, pixel_y) = window.get_screen_position();

    let supply_and_tech = get_supply_and_tech_image_locations();
    let guard = supply_and_tech.lock().unwrap_or_else(|e| e.into_inner());
    let tech_positions = &guard.tech_positions;
    let supply_positions = &guard.supply_positions;

    for pos in tech_positions {
        if x > pixel_x + pos.x
            && x < pixel_x + pos.x + SUPPLY_TECH_SIZE
            && y > pixel_y + pos.y
            && y < pixel_y + pos.y + SUPPLY_TECH_SIZE
        {
            set_window_tooltip(window, &GameText::fetch("TOOLTIP:TechBuilding"));
            return;
        }
    }

    for pos in supply_positions {
        if x > pixel_x + pos.x
            && x < pixel_x + pos.x + SUPPLY_TECH_SIZE
            && y > pixel_y + pos.y
            && y < pixel_y + pos.y + SUPPLY_TECH_SIZE
        {
            set_window_tooltip(window, &GameText::fetch("TOOLTIP:SupplyDock"));
            return;
        }
    }
}
