//! Async buddy/PS/peer update loop for `WOLGameSetupMenu.cpp`.

use super::*;

fn handle_buddy_responses() {
    let Some(queue) = get_buddy_message_queue() else {
        return;
    };
    let resp = {
        let Ok(mut queue) = queue.lock() else {
            return;
        };
        queue.get_response()
    };
    let Some(resp) = resp else {
        return;
    };

    if let Some(info) = get_gamespy_info() {
        if let Ok(mut info) = info.lock() {
            match resp.response_type {
                game_network::gamespy::buddy_thread::BuddyResponseType::Login => {}
                game_network::gamespy::buddy_thread::BuddyResponseType::Disconnect => {}
                game_network::gamespy::buddy_thread::BuddyResponseType::Message => {
                    let message = resp.message_text.clone();
                    if !message.is_empty() {
                        let sender_nick = resp.message_nick.clone();
                        let buddy_msg = BuddyMessage::new(
                            resp.profile,
                            sender_nick.into(),
                            info.get_local_profile_id(),
                            info.get_local_base_name(),
                            message,
                        );
                        info.push_buddy_message(buddy_msg);
                    }
                }
                game_network::gamespy::buddy_thread::BuddyResponseType::Request => {
                    info.add_buddy_request(
                        resp.profile,
                        resp.request_nick.clone(),
                        resp.request_email.clone(),
                        resp.request_country_code.clone(),
                    );
                }
                game_network::gamespy::buddy_thread::BuddyResponseType::Status => {
                    info.update_buddy_status(
                        resp.profile,
                        resp.status_nick.clone(),
                        resp.status_email.clone(),
                        resp.status_country_code.clone(),
                        resp.status_location.clone(),
                        resp.status_value,
                        resp.status_string.clone(),
                    );
                }
            }
        }
    }
}

fn handle_persistent_storage_responses() {
    let Some(queue) = get_ps_message_queue() else {
        return;
    };
    let resp = {
        let Ok(mut queue) = queue.lock() else {
            return;
        };
        queue.get_response()
    };
    let Some(resp) = resp else {
        return;
    };

    match resp.response_type {
        PSResponseType::CouldNotConnect => {
            gs_message_box_ok(
                &GameText::fetch("GUI:Error"),
                &GameText::fetch("GUI:PSCannotConnect"),
                None,
            );
            close_overlay(GameSpyOverlayType::PlayerInfo);
        }
        PSResponseType::Preorder => {
            if resp.preorder {
                if let Some(info) = get_gamespy_info() {
                    if let Ok(mut info) = info.lock() {
                        let profile_id = info.get_local_profile_id();
                        info.mark_player_as_preorder(profile_id);
                    }
                }
                if let Some(queue) = get_ps_message_queue() {
                    if let Ok(mut queue) = queue.lock() {
                        let stats = queue.find_player_stats_by_id(
                            get_gamespy_info()
                                .and_then(|info| {
                                    info.lock().ok().map(|guard| guard.get_local_profile_id())
                                })
                                .unwrap_or(0),
                        );
                        let mut new_resp = resp.clone();
                        new_resp.response_type = PSResponseType::PlayerStats;
                        new_resp.player = stats;
                        queue.add_response(new_resp);
                    }
                }
            }
        }
        PSResponseType::PlayerStats => {
            if let Some(info) = get_gamespy_info() {
                if let Ok(mut info) = info.lock() {
                    if resp.player.id == info.get_local_profile_id() {
                        let mut req = PeerRequest::default();
                        req.request_type = PeerRequestType::PushStats;
                        let wins: i32 = resp.player.wins.values().map(|v| *v as i32).sum();
                        let losses: i32 = resp.player.losses.values().map(|v| *v as i32).sum();
                        req.stats_wins = wins;
                        req.stats_losses = losses;
                        req.stats_rank_points =
                            game_network::rank_point_value::calculate_rank(&resp.player);
                        let favorite = game_network::get_favorite_side(&resp.player);
                        req.stats_side = if favorite < 0 { 0 } else { favorite };
                        req.stats_preorder = info.did_player_preorder(resp.player.id);
                        if let Some(peer_queue) = get_peer_message_queue() {
                            if let Ok(mut peer_queue) = peer_queue.lock() {
                                peer_queue.add_request(req);
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

pub fn wol_game_setup_menu_update(layout: &WindowLayout, _user_data: Option<&dyn std::any::Any>, owner: Option<&crate::gui::window_manager::WindowManagerOwner>) {
    let state_slot = game_setup_state(owner);
    let mut state = state_slot.borrow_mut();

    if state.is_shutting_down
        && get_shell().is_anim_finished()
        && owner.with_manager(|manager| manager.transitions_finished())
    {
        state.is_shutting_down = false;
        layout.hide(true);
        let _ = get_shell().shutdown_complete(None, state.next_screen.is_some());
        if let Some(next) = state.next_screen.take() {
            let _ = get_shell().push(&next, false);
        }
        return;
    }

    if state.raise_message_boxes {
        raise_gs_message_box();
        state.raise_message_boxes = false;
    }

    if get_shell().is_anim_finished() {
        handle_buddy_responses();
        handle_persistent_storage_responses();

        if with_gamespy_game_info(|game| game.is_game_in_progress()) {
            if get_gamespy_info()
                .and_then(|info| {
                    info.lock()
                        .ok()
                        .and_then(|guard| guard.is_disconnected_after_game_start())
                })
                .is_some()
            {
                return;
            }
        }

        let mut allowed_messages = get_gamespy_info()
            .and_then(|info| {
                info.lock()
                    .ok()
                    .map(|guard| guard.get_max_messages_per_update())
            })
            .unwrap_or(10);

        while allowed_messages > 0 {
            allowed_messages -= 1;
            let resp = get_peer_message_queue()
                .and_then(|queue| queue.lock().ok().and_then(|mut queue| queue.get_response()));
            let Some(resp) = resp else {
                break;
            };

            match resp.response_type {
                PeerResponseType::FailedToHost => {
                    if let Some(slot) = get_gamespy_info() {
                        if let Ok(mut info) = slot.lock() {
                            info.add_text(
                                GameText::fetch("GUI:GSFailedToHost"),
                                default_gamespy_colors()[GameSpyColor::Default as usize],
                                None,
                            );
                        }
                    }
                }
                PeerResponseType::GameStart => {
                    if with_gamespy_game_info(|game| game.is_in_game()) {
                        send_stats_to_other_players(&with_gamespy_game_info(|game| game.clone()));
                        if let Some(back) = state.button_back.as_ref() {
                            let _ = back.borrow_mut().enable(false);
                        }
                        close_overlay(GameSpyOverlayType::Buddy);
                        with_gamespy_game_info_mut(|game| game.start_game(0));
                    }
                }
                PeerResponseType::PlayerChangedFlags | PeerResponseType::PlayerInfo => {
                    let mut p = PlayerInfo::default();
                    p.name = resp.nick.clone().into();
                    p.profile_id = resp.player_profile_id;
                    p.flags = resp.player_flags;
                    p.wins = resp.player_wins;
                    p.losses = resp.player_losses;
                    p.locale = resp.locale.clone().into();
                    p.rank_points = resp.player_rank_points;
                    p.side = resp.player_side;
                    p.preorder = resp.player_preorder;
                    if let Some(slot) = get_gamespy_info() {
                        if let Ok(mut info) = slot.lock() {
                            info.update_player_info(p, None);
                        }
                    }
                    update_slot_list(&mut state);
                    if matches!(resp.response_type, PeerResponseType::PlayerInfo) {
                        push_gamespy_game_options();
                    }
                }
                PeerResponseType::PlayerJoin => {
                    let mut p = PlayerInfo::default();
                    p.name = resp.nick.clone().into();
                    p.profile_id = resp.player_profile_id;
                    p.flags = resp.player_flags;
                    p.wins = resp.player_wins;
                    p.losses = resp.player_losses;
                    p.locale = resp.locale.clone().into();
                    p.rank_points = resp.player_rank_points;
                    p.side = resp.player_side;
                    p.preorder = resp.player_preorder;

                    if let Some(slot) = get_gamespy_info() {
                        if let Ok(mut info) = slot.lock() {
                            info.update_player_info(p.clone(), None);
                        }
                    }

                    if p.profile_id != 0 {
                        if let Some(queue) = get_ps_message_queue() {
                            if let Ok(mut queue) = queue.lock() {
                                if queue.find_player_stats_by_id(p.profile_id).id == 0 {
                                    let mut req = PSRequest::default();
                                    req.request_type = PSRequestType::ReadPlayerStats;
                                    req.player.id = p.profile_id;
                                    queue.add_request(req);
                                }
                            }
                        }
                    }

                    if is_host() {
                        with_gamespy_game_info_mut(|game| {
                            let open_slot = (0..MAX_SLOTS)
                                .find(|&i| game.get_slot(i).map(|s| s.is_open()).unwrap_or(false));
                            if let Some(open_slot) = open_slot {
                                let mut new_slot = game_network::GameSlot::new();
                                new_slot.set_state(
                                    SlotState::Player,
                                    p.name.as_str().to_string(),
                                    resp.player_ip,
                                );
                                game.set_slot(open_slot, new_slot);
                                game.reset_accepted();
                            } else {
                                if let Some(queue) = get_peer_message_queue() {
                                    if let Ok(mut queue) = queue.lock() {
                                        let mut req = PeerRequest::default();
                                        req.request_type = PeerRequestType::UtmPlayer;
                                        req.id = "KICK/".to_string();
                                        req.nick = p.name.as_str().to_string();
                                        req.options = "GameFull".to_string();
                                        queue.add_request(req);
                                    }
                                }
                            }
                        });
                        push_gamespy_game_options();
                    }
                    update_slot_list(&mut state);
                }
                PeerResponseType::PlayerLeft => {
                    if let Some(slot) = get_gamespy_info() {
                        if let Ok(mut info) = slot.lock() {
                            info.player_left_group_room(resp.nick.clone().into());
                        }
                    }
                    if !with_gamespy_game_info(|game| game.is_game_in_progress()) {
                        with_gamespy_game_info_mut(|game| {
                            if is_host() {
                                let idx = game.get_slot_num_by_name(&resp.nick);
                                if idx >= 0 {
                                    if let Some(slot) = game.get_slot_mut(idx as usize) {
                                        slot.set_state(SlotState::Open, String::new(), 0);
                                        game.reset_accepted();
                                    }
                                }
                            }
                        });
                        push_gamespy_game_options();
                        update_slot_list(&mut state);
                    }
                }
                PeerResponseType::Message => {
                    if let Some(slot) = get_gamespy_info() {
                        if let Ok(mut info) = slot.lock() {
                            info.add_chat(
                                resp.nick.clone().into(),
                                resp.message_profile_id,
                                resp.text.clone(),
                                !resp.message_is_private,
                                resp.message_is_action,
                                Some(state.listbox_chat_id as u32),
                            );
                        }
                    }
                }
                PeerResponseType::Disconnect => {
                    let title = GameText::fetch("GUI:GSErrorTitle");
                    let reason_key = format!("GUI:GSDisconReason{}", resp.discon_reason as i32);
                    let body = GameText::fetch(&reason_key);
                    close_all_overlays();
                    gs_message_box_ok(&title, &body, None);
                    if let Some(info) = get_gamespy_info() {
                        if let Ok(mut info) = info.lock() {
                            info.reset();
                        }
                    }
                    let _ = get_shell().pop();
                }
                PeerResponseType::RoomUtm => {
                    let cmd = resp.command.clone();
                    if cmd == "SL" {
                        let mut game = with_gamespy_game_info(|game| game.clone());
                        let options = resp.command_options.trim().to_string();
                        let old_map_crc = game.get_map_crc();
                        let old_in_game = game.get_local_slot_num() >= 0;
                        let ok = parse_ascii_string_to_game_info(&mut game, &options);
                        if ok {
                            with_gamespy_game_info_mut(|info| {
                                *info = game.clone();
                            });
                            update_slot_list(&mut state);
                            let new_map_crc = game.get_map_crc();
                            if game.get_local_slot_num() >= 0 {
                                state.last_slotlist_time = now_ms();
                                if old_map_crc != new_map_crc || !old_in_game {
                                    let host_name = game
                                        .get_slot(0)
                                        .map(|slot| slot.get_name().to_string())
                                        .unwrap_or_default();
                                    let mut req = PeerRequest::default();
                                    req.request_type = PeerRequestType::UtmPlayer;
                                    req.id = "MAP".to_string();
                                    req.nick = host_name;
                                    req.options = if game
                                        .get_slot(game.get_local_slot_num() as usize)
                                        .map(|s| s.has_map())
                                        .unwrap_or(false)
                                    {
                                        "1".to_string()
                                    } else {
                                        "0".to_string()
                                    };
                                    if let Some(queue) = get_peer_message_queue() {
                                        if let Ok(mut queue) = queue.lock() {
                                            queue.add_request(req);
                                        }
                                    }
                                }
                                if !state.initial_accept_enable {
                                    if let Some(start) = state.button_start.as_ref() {
                                        let _ = start.borrow_mut().enable(true);
                                    }
                                    state.initial_accept_enable = true;
                                }
                            } else if state.last_slotlist_time != 0 {
                                state.button_pushed = true;
                                with_gamespy_game_info_mut(|info| info.reset());
                                if let Some(info) = get_gamespy_info() {
                                    if let Ok(mut info) = info.lock() {
                                        info.leave_staging_room();
                                    }
                                }
                                gs_message_box_ok(
                                    &GameText::fetch("GUI:GSErrorTitle"),
                                    &GameText::fetch("GUI:GSKicked"),
                                    None,
                                );
                                state.next_screen = Some("Menus/WOLCustomLobby.wnd".to_string());
                                let _ = get_shell().pop();
                            }
                        }
                    } else if cmd == "HWS" {
                        let game = with_gamespy_game_info(|game| game.clone());
                        let slot_num = game.get_local_slot_num();
                        if slot_num >= 0 {
                            if let Some(slot) = game.get_slot(slot_num as usize) {
                                if !slot.is_accepted() {
                                    if let Some(slot) = get_gamespy_info() {
                                        if let Ok(mut info) = slot.lock() {
                                            info.add_text(
                                                GameText::fetch("GUI:HostWantsToStart"),
                                                default_gamespy_colors()
                                                    [GameSpyColor::Default as usize],
                                                Some(state.listbox_chat_id as u32),
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                PeerResponseType::PlayerUtm => {
                    if resp.command == "STATS" {
                        if let Some(queue) = get_ps_message_queue() {
                            if let Ok(mut queue) = queue.lock() {
                                let stats = game_network::gamespy::persistent_storage_thread::GameSpyPSMessageQueue::parse_player_kv_pairs(&resp.command_options);
                                if stats.id != 0 && queue.find_player_stats_by_id(stats.id).id == 0
                                {
                                    queue.track_player_stats(stats);
                                }
                            }
                        }
                        continue;
                    }

                    let slot_num =
                        with_gamespy_game_info(|game| game.get_slot_num_by_name(&resp.nick));
                    if slot_num == 0 && !is_host() {
                        if resp.command == "KICK" {
                            state.button_pushed = true;
                            with_gamespy_game_info_mut(|info| info.reset());
                            if let Some(info) = get_gamespy_info() {
                                if let Ok(mut info) = info.lock() {
                                    info.leave_staging_room();
                                }
                            }
                            let mut message = GameText::fetch("GUI:GSKicked");
                            if resp.command_options.trim() == "GameStarted" {
                                message = GameText::fetch("GUI:GSKickedGameStarted");
                            } else if resp.command_options.trim() == "GameFull" {
                                message = GameText::fetch("GUI:GSKickedGameFull");
                            }
                            gs_message_box_ok(&GameText::fetch("GUI:GSErrorTitle"), &message, None);
                            state.next_screen = Some("Menus/WOLCustomLobby.wnd".to_string());
                            let _ = get_shell().pop();
                        }
                    } else if slot_num > 0 && is_host() {
                        if resp.command == "accept" {
                            with_gamespy_game_info_mut(|game| {
                                if let Some(slot) = game.get_slot_mut(slot_num as usize) {
                                    slot.set_accept();
                                }
                            });
                            push_gamespy_game_options();
                            update_slot_list(&mut state);
                        } else if resp.command == "MAP" {
                            let has_map =
                                resp.command_options.trim().parse::<i32>().unwrap_or(0) != 0;
                            with_gamespy_game_info_mut(|game| {
                                if let Some(slot) = game.get_slot_mut(slot_num as usize) {
                                    slot.set_map_availability(has_map);
                                }
                            });
                            update_slot_list(&mut state);
                        } else if resp.command == "REQ" {
                            let options = resp.command_options.trim();
                            let mut parts = options.split('=');
                            let key = parts.next().unwrap_or("");
                            let val_str = parts.next().unwrap_or("0");
                            let val = val_str.parse::<i32>().unwrap_or(0);
                            let mut should_unaccept = false;

                            with_gamespy_game_info_mut(|game| {
                                let current_template = game
                                    .get_slot(slot_num as usize)
                                    .map(|slot| slot.get_player_template());
                                match key {
                                    "Color" => {
                                        if val >= -1
                                            && !game.is_color_taken(val, slot_num)
                                            && current_template != Some(PLAYERTEMPLATE_OBSERVER)
                                        {
                                            if let Some(slot) = game.get_slot_mut(slot_num as usize)
                                            {
                                                slot.set_color(val);
                                            }
                                        }
                                    }
                                    "PlayerTemplate" => {
                                        if val >= PLAYERTEMPLATE_MIN
                                            && val
                                                < get_player_template_store()
                                                    .get_player_template_count()
                                        {
                                            let mut template = val;
                                            if game.old_factions_only() {
                                                if let Some(template_info) =
                                                    get_player_template_store()
                                                        .get_nth_player_template_signed(val)
                                                {
                                                    if !template_info.old_faction {
                                                        template = PLAYERTEMPLATE_RANDOM;
                                                    }
                                                }
                                            }
                                            if let Some(slot) = game.get_slot_mut(slot_num as usize)
                                            {
                                                slot.set_player_template(template);
                                                if template == PLAYERTEMPLATE_OBSERVER {
                                                    slot.set_color(-1);
                                                    slot.set_start_pos(-1);
                                                    slot.set_team_number(-1);
                                                }
                                            }
                                            should_unaccept = true;
                                        }
                                    }
                                    "StartPos" => {
                                        if val >= -1
                                            && !game.is_start_position_taken(val, slot_num)
                                            && current_template != Some(PLAYERTEMPLATE_OBSERVER)
                                        {
                                            if let Some(slot) = game.get_slot_mut(slot_num as usize)
                                            {
                                                slot.set_start_pos(val);
                                            }
                                            should_unaccept = true;
                                        }
                                    }
                                    "Team" => {
                                        if val >= -1
                                            && val < (MAX_SLOTS / 2) as i32
                                            && current_template != Some(PLAYERTEMPLATE_OBSERVER)
                                        {
                                            if let Some(slot) = game.get_slot_mut(slot_num as usize)
                                            {
                                                slot.set_team_number(val);
                                            }
                                            should_unaccept = true;
                                        }
                                    }
                                    "IP" => {
                                        if let Ok(ip) = val_str.parse::<u32>() {
                                            if let Some(slot) = game.get_slot_mut(slot_num as usize)
                                            {
                                                slot.set_ip(ip);
                                            }
                                            should_unaccept = true;
                                        }
                                    }
                                    "NAT" => {
                                        if let Some(slot) = game.get_slot_mut(slot_num as usize) {
                                            slot.set_nat_behavior(firewall_behavior_from_int(val));
                                        }
                                    }
                                    "Ping" => {}
                                    _ => {}
                                }
                                if should_unaccept {
                                    game.reset_accepted();
                                }
                            });

                            push_gamespy_game_options();
                            update_slot_list(&mut state);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

pub(super) fn firewall_behavior_from_int(value: i32) -> FirewallBehaviorType {
    match value {
        1 => FirewallBehaviorType::Simple,
        2 => FirewallBehaviorType::DumbMangling,
        4 => FirewallBehaviorType::SmartMangling,
        8 => FirewallBehaviorType::NetgearBug,
        16 => FirewallBehaviorType::SimplePortAllocation,
        32 => FirewallBehaviorType::RelativePortAllocation,
        64 => FirewallBehaviorType::DestinationPortDelta,
        _ => FirewallBehaviorType::Unknown,
    }
}
