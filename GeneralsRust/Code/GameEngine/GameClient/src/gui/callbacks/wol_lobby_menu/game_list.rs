//! Render the lobby's game list and its selected room details.

use super::*;

pub fn refresh_game_list_boxes(owner: Option<&crate::gui::window_manager::WindowManagerOwner>) {
    let Some(listbox_window) = get_game_list_box() else {
        return;
    };
    let mut listbox_guard = listbox_window.borrow_mut();
    let Some(listbox) = listbox_guard.list_box_mut() else {
        return;
    };

    let previous_top = listbox.get_top_visible_entry();
    let selected = listbox.selected_indices().first().copied();
    let selected_id = selected
        .and_then(|idx| listbox.get_item_data(idx))
        .and_then(|data| {
            if let ListBoxItemData::Integer(id) = data {
                Some(*id)
            } else {
                None
            }
        })
        .unwrap_or(0);
    listbox.clear();
    let show_map = get_game_info_list_box().is_none();

    let info_slot = get_gamespy_info();
    let info = info_slot.as_ref().and_then(|slot| slot.lock().ok());
    let Some(info) = info else {
        return;
    };

    let mut rooms: Vec<GameSpyStagingRoom> =
        info.get_staging_room_list().values().cloned().collect();
    let (exe_crc, ini_crc) = get_global_data()
        .map(|data| {
            let guard = data.read();
            (guard.exe_crc, guard.ini_crc)
        })
        .unwrap_or((0, 0));
    let buddies_in_staging: std::collections::HashSet<String> = info
        .get_buddy_map()
        .values()
        .filter(|buddy| {
            buddy.status == game_network::gamespy::peer_defs::GameSpyBuddyStatus::Staging
        })
        .map(|buddy| buddy.location_string.to_lowercase())
        .collect();
    let sort_type = {
        let slot = wol_state(owner);
        slot.borrow().sort_type
    };
    let sort_buddies = {
        let slot = wol_state(owner);
        slot.borrow().sort_buddies
    };
    let ladder_arc = get_ladder_list();
    let ladder_list = ladder_arc.as_ref().and_then(|list| list.read().ok());
    rooms.sort_by(|a, b| {
        let a_crc_bad = exe_crc != 0 && (a.exe_crc != exe_crc || a.ini_crc != ini_crc);
        let b_crc_bad = exe_crc != 0 && (b.exe_crc != exe_crc || b.ini_crc != ini_crc);
        if a_crc_bad != b_crc_bad {
            return if a_crc_bad {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Less
            };
        }
        let a_unknown_ladder = a.ladder_port != 0
            && ladder_list
                .as_ref()
                .and_then(|list| list.find_ladder(&a.ladder_ip, a.ladder_port))
                .is_none();
        let b_unknown_ladder = b.ladder_port != 0
            && ladder_list
                .as_ref()
                .and_then(|list| list.find_ladder(&b.ladder_ip, b.ladder_port))
                .is_none();
        if a_unknown_ladder != b_unknown_ladder {
            return if a_unknown_ladder {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Less
            };
        }
        let a_non_obs = a.num_players.saturating_sub(a.num_observers);
        let b_non_obs = b.num_players.saturating_sub(b.num_observers);
        let a_full = a_non_obs == a.max_players || a.num_players == MAX_SLOTS as i32;
        let b_full = b_non_obs == b.max_players || b.num_players == MAX_SLOTS as i32;
        if a_full != b_full {
            return if a_full {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Less
            };
        }
        if sort_buddies {
            let a_host = a.player_names[0].as_str().to_lowercase();
            let b_host = b.player_names[0].as_str().to_lowercase();
            let a_has_buddy = !a_host.is_empty() && buddies_in_staging.contains(&a_host);
            let b_has_buddy = !b_host.is_empty() && buddies_in_staging.contains(&b_host);
            if a_has_buddy != b_has_buddy {
                return if a_has_buddy {
                    std::cmp::Ordering::Less
                } else {
                    std::cmp::Ordering::Greater
                };
            }
        }
        match sort_type {
            GameSortType::AlphaAscending => a.name.cmp(&b.name),
            GameSortType::AlphaDescending => b.name.cmp(&a.name),
            GameSortType::PingAscending => info
                .get_ping_value(&a.host_ping)
                .cmp(&info.get_ping_value(&b.host_ping)),
            GameSortType::PingDescending => info
                .get_ping_value(&b.host_ping)
                .cmp(&info.get_ping_value(&a.host_ping)),
        }
    });
    let config = GameSpyConfig::new_sync();
    let (_, _, cutoff_good, cutoff_bad) = config.get_ping_config();

    for room in rooms.iter() {
        let name = room.name.clone();
        let mut map_name = room.map_name.as_str().to_string();
        if let Ok(mut cache) = get_map_cache_manager().lock() {
            cache.update_cache();
            if let Some(meta) = cache.find_map(room.map_name.as_str()) {
                map_name = meta.display_name.as_str().to_string();
            }
        }
        if map_name.is_empty() {
            let raw = room.map_name.as_str();
            let trimmed = raw.rsplit(['\\', '/']).next().unwrap_or(raw);
            map_name = trimmed.to_string();
        }
        let players = format!("{}/{}", room.num_players.max(0), room.max_players.max(0));
        let ping = info.get_ping_value(&room.host_ping);

        let mut color = default_gamespy_colors()[GameSpyColor::Game as usize];
        let non_obs = room.num_players.saturating_sub(room.num_observers);
        if exe_crc != 0 && (room.exe_crc != exe_crc || room.ini_crc != ini_crc) {
            color = default_gamespy_colors()[GameSpyColor::GameCrcMismatch as usize];
        } else if non_obs == room.max_players || room.num_players == MAX_SLOTS as i32 {
            color = default_gamespy_colors()[GameSpyColor::GameFull as usize];
        }
        let index = listbox.add_item_with_color(&name, packed_ui_color(color));
        let _ = listbox.set_item_data(index, Some(ListBoxItemData::Integer(room.id)));

        if show_map {
            let _ = listbox.set_item_column_data(index, 1, ListBoxItemData::Text(map_name.clone()));
            if room.ladder_port != 0 {
                if let Some(list) = ladder_list.as_ref() {
                    if let Some(ladder) = list.find_ladder(&room.ladder_ip, room.ladder_port) {
                        let _ = listbox.set_item_column_data(
                            index,
                            2,
                            ListBoxItemData::Text(ladder.name.clone()),
                        );
                    } else {
                        let _ = listbox.set_item_column_data(
                            index,
                            2,
                            ListBoxItemData::Text(GameText::fetch("GUI:UnknownLadder")),
                        );
                    }
                } else {
                    let _ = listbox.set_item_column_data(
                        index,
                        2,
                        ListBoxItemData::Text(GameText::fetch("GUI:UnknownLadder")),
                    );
                }
            } else {
                let _ = listbox.set_item_column_data(
                    index,
                    2,
                    ListBoxItemData::Text(GameText::fetch("GUI:NoLadder")),
                );
            }
        } else {
            let _ = listbox.set_item_column_data(index, 1, ListBoxItemData::Text(" ".to_string()));
            let _ = listbox.set_item_column_data(index, 2, ListBoxItemData::Text(" ".to_string()));
        }

        let _ = listbox.set_item_column_data(index, 3, ListBoxItemData::Text(players));

        if room.has_password {
            let (width, height) = mapped_image_size("Password");
            let _ = listbox.set_item_column_data(
                index,
                4,
                ListBoxItemData::Image {
                    name: "Password".to_string(),
                    width,
                    height,
                    text: None,
                },
            );
        } else {
            let _ = listbox.set_item_column_data(index, 4, ListBoxItemData::Text(" ".to_string()));
        }

        if room.allow_observers {
            let _ = listbox.set_item_column_data(
                index,
                5,
                ListBoxItemData::Image {
                    name: "Observer".to_string(),
                    width: 10,
                    height: 10,
                    text: None,
                },
            );
        } else {
            let _ = listbox.set_item_column_data(index, 5, ListBoxItemData::Text(" ".to_string()));
        }

        if room.use_stats {
            let (width, height) = mapped_image_size("GoodStatsIcon");
            let _ = listbox.set_item_column_data(
                index,
                6,
                ListBoxItemData::Image {
                    name: "GoodStatsIcon".to_string(),
                    width,
                    height,
                    text: None,
                },
            );
        }

        let (width, height) = mapped_image_size("Ping03");
        let ping_icon = if ping <= cutoff_good {
            "Ping03"
        } else if ping <= cutoff_bad {
            "Ping02"
        } else {
            "Ping01"
        };
        let _ = listbox.set_item_column_data(
            index,
            7,
            ListBoxItemData::Image {
                name: ping_icon.to_string(),
                width,
                height,
                text: Some(ping.to_string()),
            },
        );

        if selected_id != 0 && room.id == selected_id {
            listbox.set_selected_indices(&[index]);
        }
    }

    listbox.set_top_visible_entry(previous_top);

    if let Some(info_box) = get_game_info_list_box() {
        let listbox_ref = listbox_window.borrow();
        refresh_game_info_list_box(&*listbox_ref, &info_box);
    }
}

pub(super) fn refresh_game_info_list_box(
    game_list: &GameWindow,
    info_window: &Rc<RefCell<GameWindow>>,
) {
    let Some(WindowWidget::ListBox(game_list)) = game_list.widget() else {
        return;
    };
    let mut info_window = info_window.borrow_mut();
    let Some(info_list) = info_window.list_box_mut() else {
        return;
    };

    let selected = game_list.selected_indices().first().copied();
    let Some(selected) = selected else {
        return;
    };
    let Some(id_data) = game_list.get_item_data(selected) else {
        return;
    };
    let game_id = match id_data {
        ListBoxItemData::Integer(id) => *id,
        _ => return,
    };

    let Some(room) = crate::gui::callbacks::online_callback_support::with_gamespy_info(|info| {
        info.find_staging_room_by_id(game_id).cloned()
    })
    .flatten() else {
        return;
    };

    info_list.clear();
    info_list.add_item_with_color(
        &format!("{}", room.name),
        packed_ui_color(default_gamespy_colors()[GameSpyColor::Default as usize]),
    );
    info_list.add_item_with_color(
        &format!("Map: {}", room.map_name.as_str()),
        packed_ui_color(default_gamespy_colors()[GameSpyColor::Default as usize]),
    );
    info_list.add_item_with_color(
        &format!("Players: {}/{}", room.num_players, room.max_players),
        packed_ui_color(default_gamespy_colors()[GameSpyColor::Default as usize]),
    );
}
