//! Match launch validation, stats broadcast, slash commands, and selectable-slot helpers for `WOLGameSetupMenu.cpp`.

use super::*;

pub(super) fn send_stats_to_other_players(game: &GameInfo) {
    let Some(queue) = get_peer_message_queue() else {
        return;
    };
    let Some(ps_queue) = get_ps_message_queue() else {
        return;
    };

    let profile_id = get_gamespy_info()
        .and_then(|info| info.lock().ok().map(|guard| guard.get_local_profile_id()))
        .unwrap_or(0);

    let stats = ps_queue
        .lock()
        .ok()
        .map(|queue| queue.find_player_stats_by_id(profile_id))
        .unwrap_or_default();

    let mut sub_stats = PSPlayerStats::default();
    sub_stats.id = stats.id;
    sub_stats.wins = stats.wins.clone();
    sub_stats.losses = stats.losses.clone();
    sub_stats.discons = stats.discons.clone();
    sub_stats.desyncs = stats.desyncs.clone();
    sub_stats.games = stats.games.clone();
    sub_stats.locale = stats.locale;
    sub_stats.games_as_random = stats.games_as_random;
    sub_stats.last_ladder_port = stats.last_ladder_port;
    sub_stats.last_ladder_host = stats.last_ladder_host.clone();

    let stats_string = game_network::gamespy::persistent_storage_thread::GameSpyPSMessageQueue::format_player_kv_pairs(&sub_stats);
    let options = format!("{} {}", profile_id, stats_string);

    let local_index = game.get_local_slot_num();
    if let Ok(mut queue) = queue.lock() {
        for i in 0..MAX_SLOTS {
            if i as i32 == local_index {
                continue;
            }
            if let Some(slot) = game.get_slot(i) {
                if slot.is_human() {
                    let mut req = PeerRequest::default();
                    req.request_type = PeerRequestType::UtmPlayer;
                    req.id = "STATS/".to_string();
                    req.nick = slot.get_name().to_string();
                    req.options = options.clone();
                    queue.add_request(req);
                }
            }
        }
    }
}

pub(super) fn start_pressed(state: &mut WolGameSetupState) {
    let game = with_gamespy_game_info(|info| info.clone());
    if !game.is_in_game() {
        return;
    }

    let map_name = game.get_map().to_string();
    let cache = get_map_cache_manager();
    let cache_guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    // C++ Menus/WOLGameSetupMenu.cpp:839-849: refuse to start when map metadata is missing.
    let Some(map_meta) = cache_guard.find_map(&map_name) else {
        return;
    };
    let will_transfer = !map_meta.is_official;
    let map_display_name = map_meta.display_name.as_str().to_string();

    let mut is_ready = true;
    let mut all_have_map = true;
    let mut player_count = 0;
    let mut human_count = 0;

    for i in 0..MAX_SLOTS {
        if let Some(slot) = game.get_slot(i) {
            if slot.is_human() && !slot.is_accepted() {
                is_ready = false;
                // C++ Menus/WOLGameSetupMenu.cpp:804-828: unofficial maps will be
                // transferred, so only report PlayerNoMap when !hasMap && !willTransfer.
                if !slot.has_map() && !will_transfer {
                    let msg = GameText::fetch("GUI:PlayerNoMap")
                        .replace("%s", slot.get_name())
                        .replace("%2", &map_display_name);
                    if let Some(slot) = get_gamespy_info() {
                        if let Ok(mut info) = slot.lock() {
                            info.add_text(
                                msg,
                                default_gamespy_colors()[GameSpyColor::Default as usize],
                                Some(state.listbox_chat_id as u32),
                            );
                        }
                    }
                    all_have_map = false;
                }
            }
            if slot.is_occupied() && slot.get_player_template() != PLAYERTEMPLATE_OBSERVER {
                player_count += 1;
                if slot.is_human() {
                    human_count += 1;
                }
            }
        }
    }

    if map_meta.num_players < player_count {
        if is_host() {
            let msg = GameText::fetch("LAN:TooManyPlayers")
                .replace("%d", &map_meta.num_players.to_string());
            if let Some(slot) = get_gamespy_info() {
                if let Ok(mut info) = slot.lock() {
                    info.add_text(
                        msg,
                        default_gamespy_colors()[GameSpyColor::Default as usize],
                        Some(state.listbox_chat_id as u32),
                    );
                }
            }
        }
        return;
    }

    let min_players = game_engine::common::ini::get_global_data()
        .map(|data| data.read().net_min_players)
        .unwrap_or(2);
    if min_players > 0 && human_count == 0 {
        if is_host() {
            let msg = GameText::fetch("GUI:NeedHumanPlayers");
            if let Some(slot) = get_gamespy_info() {
                if let Ok(mut info) = slot.lock() {
                    info.add_text(
                        msg,
                        default_gamespy_colors()[GameSpyColor::Default as usize],
                        Some(state.listbox_chat_id as u32),
                    );
                }
            }
        }
        return;
    }

    if player_count < min_players {
        if is_host() {
            let msg =
                GameText::fetch("LAN:NeedMorePlayers").replace("%d", &player_count.to_string());
            if let Some(slot) = get_gamespy_info() {
                if let Ok(mut info) = slot.lock() {
                    info.add_text(
                        msg,
                        default_gamespy_colors()[GameSpyColor::Default as usize],
                        Some(state.listbox_chat_id as u32),
                    );
                }
            }
        }
        return;
    }

    let mut num_random = 0;
    let mut teams = HashSet::new();
    for i in 0..MAX_SLOTS {
        if let Some(slot) = game.get_slot(i) {
            if slot.is_occupied() && slot.get_player_template() != PLAYERTEMPLATE_OBSERVER {
                let team = slot.get_team_number();
                if team >= 0 {
                    teams.insert(team);
                } else {
                    num_random += 1;
                }
            }
        }
    }

    if num_random + teams.len() < min_players as usize {
        if is_host() {
            let msg = GameText::fetch("LAN:NeedMoreTeams");
            if let Some(slot) = get_gamespy_info() {
                if let Ok(mut info) = slot.lock() {
                    info.add_text(
                        msg,
                        default_gamespy_colors()[GameSpyColor::Default as usize],
                        Some(state.listbox_chat_id as u32),
                    );
                }
            }
        }
        return;
    }

    if num_random + teams.len() < 2 {
        let msg = GameText::fetch("GUI:SandboxMode");
        if let Some(slot) = get_gamespy_info() {
            if let Ok(mut info) = slot.lock() {
                info.add_text(
                    msg,
                    default_gamespy_colors()[GameSpyColor::Default as usize],
                    Some(state.listbox_chat_id as u32),
                );
            }
        }
    }

    if is_ready {
        if let Some(queue) = get_peer_message_queue() {
            if let Ok(mut queue) = queue.lock() {
                let mut req = PeerRequest::default();
                req.request_type = PeerRequestType::StartGame;
                queue.add_request(req);
            }
        }

        send_stats_to_other_players(&game);

        if let Some(back) = state.button_back.as_ref() {
            let _ = back.borrow_mut().enable(false);
        }
        close_overlay(GameSpyOverlayType::Buddy);
        with_gamespy_game_info_mut(|info| info.start_game(0));
    } else if all_have_map {
        if let Some(slot) = get_gamespy_info() {
            if let Ok(mut info) = slot.lock() {
                info.add_text(
                    GameText::fetch("GUI:NotifiedStartIntent"),
                    default_gamespy_colors()[GameSpyColor::Default as usize],
                    Some(state.listbox_chat_id as u32),
                );
            }
        }
        if let Some(queue) = get_peer_message_queue() {
            if let Ok(mut queue) = queue.lock() {
                let mut req = PeerRequest::default();
                req.request_type = PeerRequestType::UtmRoom;
                req.id = "HWS/".to_string();
                req.options = "true".to_string();
                queue.add_request(req);
            }
        }
    }
}

pub(super) fn handle_slash_command(text: &str) -> bool {
    if !text.starts_with('/') {
        return false;
    }
    let mut parts = text[1..].split_whitespace();
    let cmd = parts.next().unwrap_or("").to_lowercase();

    if cmd == "host" {
        let msg = format!("Hosting qr2:{} thread:{}", 0, 0);
        if let Some(slot) = get_gamespy_info() {
            if let Ok(mut info) = slot.lock() {
                info.add_text(
                    msg,
                    default_gamespy_colors()[GameSpyColor::Default as usize],
                    None,
                );
            }
        }
        return true;
    }
    if cmd == "me" {
        let action = text.strip_prefix("/me ").unwrap_or("");
        if !action.is_empty() {
            if let Some(slot) = get_gamespy_info() {
                if let Ok(mut info) = slot.lock() {
                    info.send_chat(action.to_string(), true, None);
                }
            }
            return true;
        }
    }
    false
}

pub(super) fn next_selectable_player(game: &GameInfo, start: usize) -> Option<usize> {
    if !is_host() {
        return None;
    }
    for i in start..MAX_SLOTS {
        if let Some(slot) = game.get_slot(i) {
            if slot.get_start_pos() == -1
                && ((i as i32 == game.get_local_slot_num()
                    && slot.get_player_template() != PLAYERTEMPLATE_OBSERVER)
                    || slot.is_ai())
            {
                return Some(i);
            }
        }
    }
    None
}

pub(super) fn first_selectable_player(game: &GameInfo) -> usize {
    if !is_host() {
        return game.get_local_slot_num().max(0) as usize;
    }
    let local_slot = game.get_local_slot_num().max(0) as usize;
    if let Some(slot) = game.get_slot(local_slot) {
        if slot.get_player_template() != PLAYERTEMPLATE_OBSERVER {
            return local_slot;
        }
    }
    for i in 0..MAX_SLOTS {
        if game.get_slot(i).map(|slot| slot.is_ai()).unwrap_or(false) {
            return i;
        }
    }
    local_slot
}
