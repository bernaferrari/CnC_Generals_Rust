fn grab_multi_player_info(
    state: &mut ScoreScreenState,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    session_port: Option<&dyn generals_presentation::client_ports::ClientUiCallbackPort>,
) {
    if let Some(players) = score_screen_roster(&state.parent) {
        grab_multi_player_info_from_snapshot(state, receiving_manager, &players);
        return;
    }
    let __arc_bind = ThePlayerList();

    let Ok(list) = __arc_bind.read() else {
        return;
    };

    // C++ grabMultiPlayerInfo: MutiPlayer_ScoreScreen + WIN_STATUS_IMAGE.
    if list.get_local_player().is_some() {
        set_window_image(&state.parent, "MutiPlayer_ScoreScreen");
    }

    // Only player0..player{MAX_SLOTS-1}. Civilians/script sides are not named playerN.
    let mut players: Vec<(i32, std::sync::Arc<std::sync::RwLock<Player>>)> = Vec::new();
    let mut adder = 1;
    for i in 0..MAX_SLOTS {
        let name = format!("player{i}");
        let Some(player_arc) = list.find_player_by_name(&name) else {
            continue;
        };
        let Ok(player) = player_arc.read() else {
            continue;
        };
        let mut score = player.get_score_keeper().get_total_score();
        if players.iter().any(|(existing, _)| *existing == score) {
            score += adder;
            adder += 1;
        }
        drop(player);
        players.push((score, player_arc));
    }

    players.sort_by(|a, b| b.0.cmp(&a.0));

    hide_windows(state, players.len() as i32, receiving_manager);
    for (index, (_, player_arc)) in players.into_iter().enumerate() {
        if let Ok(player) = player_arc.read() {
            if player.is_player_observer() {
                set_observer_windows(state, &player, index as i32, receiving_manager);
            } else {
                populate_player_info(
                    state,
                    &player,
                    index as i32,
                    receiving_manager,
                    session_port,
                );
            }
        }
    }
}

fn score_screen_is_single_player(parent: &Option<Rc<RefCell<GameWindow>>>) -> bool {
    parent
        .as_ref()
        .and_then(|window| {
            window
                .borrow()
                .get_user_data::<ScoreScreenAcademySnapshot>()
                .and_then(|snapshot| snapshot.is_single_player)
        })
        .unwrap_or(false)
}

fn snapshot_player_rows(roster: &[ScoreScreenPlayerSnapshot]) -> Vec<&ScoreScreenPlayerSnapshot> {
    (0..MAX_SLOTS)
        .filter_map(|index| {
            let slot = format!("player{index}");
            roster.iter().find(|player| player.player_name == slot)
        })
        .collect()
}

fn ranked_snapshot_players(roster: &[ScoreScreenPlayerSnapshot])
    -> (usize, std::collections::BTreeMap<i32, &ScoreScreenPlayerSnapshot>)
{
    let mut ranked = std::collections::BTreeMap::new();
    let mut player_count = 0;
    let mut adder = 1;
    for player in snapshot_player_rows(roster) {
        player_count += 1;
        let mut score = player.score_keeper.total_score();
        if ranked.contains_key(&score) {
            score += adder;
            adder += 1;
        }
        // C++ inserts into std::map after its one collision adjustment. If
        // that adjusted key is already present, insertion replaces its row.
        ranked.insert(score, player);
    }
    (player_count, ranked)
}

fn grab_multi_player_info_from_snapshot(
    state: &mut ScoreScreenState,
    manager: &mut crate::gui::window_manager::WindowManager,
    roster: &[ScoreScreenPlayerSnapshot],
) {
    if roster.iter().any(|player| player.is_local) {
        set_window_image(&state.parent, "MutiPlayer_ScoreScreen");
    }
    let (player_count, ranked) = ranked_snapshot_players(roster);
    hide_windows(state, player_count as i32, manager);
    for (index, (_, player)) in ranked.into_iter().rev().enumerate() {
        if player.is_observer {
            populate_snapshot_observer(state, player, index as i32, manager);
        } else {
            populate_snapshot_player(state, player, index as i32, manager);
        }
    }
}

fn grab_single_player_info_from_snapshot(
    state: &mut ScoreScreenState,
    manager: &mut crate::gui::window_manager::WindowManager,
    roster: &[ScoreScreenPlayerSnapshot],
    is_single_player: bool,
) {
    let Some(local) = roster.iter().find(|player| player.is_local) else {
        return;
    };
    if !local.score_screen_image.is_empty() {
        set_window_image(&state.parent, &local.score_screen_image);
    }
    let mut count = 0;
    let score_local = if local.is_observer {
        let Some(human) = roster.iter().find(|player| player.is_human) else {
            return;
        };
        populate_snapshot_player(state, human, count, manager);
        count += 1;
        human
    } else {
        populate_snapshot_player(state, local, count, manager);
        count += 1;
        local
    };
    for (label, gather, color) in campaign_side_rows(roster, score_local, is_single_player) {
        populate_side_info(state, &GameText::fetch(&label), &gather, count, color, manager);
        count += 1;
    }
    hide_windows(state, count, manager);
}

fn campaign_side_rows(
    roster: &[ScoreScreenPlayerSnapshot],
    score_local: &ScoreScreenPlayerSnapshot,
    is_single_player: bool,
) -> Vec<(String, ScoreGather, u32)> {
    let mut rows = Vec::new();
    for (side, is_friend) in [
        ("USA", true),
        ("China", true),
        ("GLA", true),
        ("USA", false),
        ("China", false),
        ("GLA", false),
    ] {
        let mut gather = ScoreGather::default();
        let mut included = false;
        let mut color = 0xffff_ffff;
        for player in roster {
            if player.id == score_local.id
                || player.base_side != side
                || (is_single_player && !player.list_in_score_screen)
                || !include_in_campaign_side_row(is_friend, player.relationship_to_local)
            {
                continue;
            }
            let score = &player.score_keeper;
            gather.total_buildings_built += score.get_total_buildings_built();
            gather.total_buildings_destroyed += score.get_total_buildings_destroyed();
            gather.total_buildings_lost += score.get_total_buildings_lost();
            gather.total_money_earned += score.get_total_money_earned();
            gather.total_money_spent += score.get_total_money_spent();
            gather.total_units_built += score.get_total_units_built();
            gather.total_units_destroyed += score.get_total_units_destroyed();
            gather.total_units_lost += score.get_total_units_lost();
            gather.side_icon = player.side_icon.clone();
            color = player.color_argb;
            included = true;
        }
        if included {
            let label = format!("GUI:{side}{}", if is_friend { "Allies" } else { "Enemies" });
            rows.push((label, gather, color));
        }
    }
    rows
}

fn populate_snapshot_observer(
    state: &mut ScoreScreenState,
    player: &ScoreScreenPlayerSnapshot,
    pos: i32,
    manager: &mut crate::gui::window_manager::WindowManager,
) {
    if !(0..MAX_SLOTS).contains(&pos) {
        return;
    }
    let player_win = find_child(
        &state.parent,
        &format!("ScoreScreen.wnd:StaticTextPlayer{pos}"),
    );
    if let Some(win) = player_win.as_ref() {
        set_text(win, &player.display_name);
        let _ = win.borrow_mut().hide(false, manager);
        set_text_color(win, 0xffff_ffff);
    }
    hide_window(
        &find_child(
            &state.parent,
            &format!("ScoreScreen.wnd:StaticTextObserver{pos}"),
        ),
        false,
        manager,
    );
    for field in [
        "StaticTextUnitsBuilt",
        "StaticTextUnitsLost",
        "StaticTextUnitsDestroyed",
        "StaticTextBuildingsBuilt",
        "StaticTextBuildingsLost",
        "StaticTextBuildingsDestroyed",
        "StaticTextResources",
    ] {
        hide_window(
            &find_child(&state.parent, &format!("ScoreScreen.wnd:{field}{pos}")),
            true,
            manager,
        );
    }
    let winner = find_child(
        &state.parent,
        &format!("ScoreScreen.wnd:GameWindowWinner{pos}"),
    );
    hide_window(&winner, false, manager);
    if !player.side_icon.is_empty() {
        set_window_image(&winner, &player.side_icon);
    }
}

fn persist_snapshot_skirmish_honors(
    game: &SkirmishLobby,
    player: &ScoreScreenPlayerSnapshot,
    outcome: &ScoreScreenSkirmishOutcome,
    score: &game_engine::common::rts::score_keeper::ScoreKeeper,
    end_frame: u32,
) {
    if should_skip_skirmish_honor_persist(
        outcome.sandbox,
        outcome.allied_defeat,
        outcome.allied_victory,
        outcome.local_player_active,
    ) {
        return;
    }
    let mut stats = SkirmishBattleHonors::new();
    if outcome.allied_victory {
        stats.set_wins(stats.get_wins() + 1);
        stats.set_win_streak(stats.get_win_streak() + 1);
        let best = stats.get_best_win_streak().max(stats.get_win_streak());
        stats.set_best_win_streak(best);
        update_skirmish_battle_honors(&mut stats, &player.side, score, end_frame, game);
        let mut challenge_medals = stats.get_challenge_medals();
        update_challenge_medals(&mut challenge_medals, game);
        stats.set_challenge_medals(challenge_medals);
    } else {
        stats.set_losses(stats.get_losses() + 1);
        stats.set_win_streak(0);
    }
    let last_general = stats.get_last_general();
    stats.set_last_general(player.side.clone());
    if last_general == stats.get_last_general() {
        stats.set_num_games_loyal(stats.get_num_games_loyal() + 1);
    } else {
        stats.set_num_games_loyal(0);
    }
    let _ = stats.write();
}

fn populate_snapshot_player(
    state: &mut ScoreScreenState,
    player: &ScoreScreenPlayerSnapshot,
    pos: i32,
    manager: &mut crate::gui::window_manager::WindowManager,
) {
    if !(0..MAX_SLOTS).contains(&pos) {
        return;
    }
    let color = player.color_argb;
    let player_win = find_child(
        &state.parent,
        &format!("ScoreScreen.wnd:StaticTextPlayer{pos}"),
    );
    if let Some(win) = player_win {
        let label = if state.override_player_display_name {
            GameText::fetch("GUI:Player")
        } else {
            player.display_name.clone()
        };
        set_text(&win, &label);
        let _ = win.borrow_mut().hide(false, manager);
        set_text_color(&win, color);
    }
    hide_window(
        &find_child(
            &state.parent,
            &format!("ScoreScreen.wnd:StaticTextObserver{pos}"),
        ),
        true,
        manager,
    );
    let score = &player.score_keeper;
    for (field, value) in [
        ("StaticTextUnitsBuilt", score.get_total_units_built()),
        ("StaticTextUnitsLost", score.get_total_units_lost()),
        (
            "StaticTextUnitsDestroyed",
            score.get_total_units_destroyed(),
        ),
        (
            "StaticTextBuildingsBuilt",
            score.get_total_buildings_built(),
        ),
        ("StaticTextBuildingsLost", score.get_total_buildings_lost()),
        (
            "StaticTextBuildingsDestroyed",
            score.get_total_buildings_destroyed(),
        ),
        ("StaticTextResources", score.get_total_money_earned()),
    ] {
        if let Some(win) = find_child(&state.parent, &format!("ScoreScreen.wnd:{field}{pos}")) {
            set_text(&win, &value.to_string());
            set_text_color(&win, color);
            let _ = win.borrow_mut().hide(false, manager);
        }
    }
    if player.is_local {
        if let Some(listbox) = state.listbox_academy.as_ref() {
            let _ = listbox.borrow_mut().hide(false, manager);
            hide_window(&state.static_text_academy_title, false, manager);
            if let Some(snapshot) = state.parent.as_ref().and_then(|window| {
                window
                    .borrow()
                    .get_user_data::<ScoreScreenAcademySnapshot>()
                    .cloned()
            }) {
                let mut listbox = listbox.borrow_mut();
                if let Some(widget) = listbox.list_box_mut() {
                    for index in 0..snapshot.advice.num_tips.max(0) as usize {
                        if let Some(tip) = snapshot.advice.advice.get(index) {
                            if !tip.is_empty() {
                                widget.add_item(&GameText::fetch(tip));
                            }
                        }
                    }
                }
            }
        }
    }
    let winner = find_child(
        &state.parent,
        &format!("ScoreScreen.wnd:GameWindowWinner{pos}"),
    );
    hide_window(&winner, false, manager);
    if !player.side_icon.is_empty() {
        set_window_image(&winner, &player.side_icon);
    }
    if state.screen_type == ScoreScreenType::Skirmish && player.is_local {
        if let Some(outcome) = state.parent.as_ref().and_then(|window| {
            window
                .borrow()
                .get_user_data::<ScoreScreenAcademySnapshot>()
                .and_then(|snapshot| snapshot.skirmish_outcome)
        }) {
            let lobby = state.skirmish_lobby();
            let lobby = match lobby.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            persist_snapshot_skirmish_honors(
                lobby.lobby(),
                player,
                &outcome,
                score,
                score_end_frame(&state.parent),
            );
        }
    }
}

fn grab_single_player_info(
    state: &mut ScoreScreenState,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    session_port: Option<&dyn generals_presentation::client_ports::ClientUiCallbackPort>,
) {
    if let Some(players) = score_screen_roster(&state.parent) {
        grab_single_player_info_from_snapshot(
            state,
            receiving_manager,
            &players,
            score_screen_is_single_player(&state.parent),
        );
        return;
    }
    let __arc_bind = ThePlayerList();

    let Ok(list) = __arc_bind.read() else {
        return;
    };
    let Some(local_player_arc) = list.get_local_player() else {
        return;
    };
    let Ok(local_player) = local_player_arc.read() else {
        return;
    };

    let mut player_count = 0;
    if !local_player.is_player_observer() {
        populate_player_info(state, &local_player, player_count, receiving_manager, session_port);
        player_count += 1;
    } else {
        for player_arc in list.iter() {
            if let Ok(player) = player_arc.read() {
                if player.get_player_type() == PlayerType::Human {
                    populate_player_info(state, &player, player_count, receiving_manager, session_port);
                    player_count += 1;
                    break;
                }
            }
        }
    }

    if let Some(template) = local_player.get_player_template() {
        set_window_image(&state.parent, template.get_score_screen());
    }

    for (side, is_friend) in [
        ("USA", true),
        ("China", true),
        ("GLA", true),
        ("USA", false),
        ("China", false),
        ("GLA", false),
    ] {
        let mut gather = ScoreGather::default();
        let mut populate = false;
        let mut color = 0xffffffffu32;

        for player_arc in list.iter() {
            if let Ok(player) = player_arc.read() {
                if player.get_player_index() == local_player.get_player_index() {
                    continue;
                }
                let game_mode = session_port
                    .map(|port| port.get_game_mode())
                    .unwrap_or_else(TheGameLogic::get_game_mode);
                if player.get_base_side().eq_ignore_ascii_case(side)
                    && (game_mode != GAME_SINGLE_PLAYER || player.get_list_in_score_screen())
                {
                    let relationship = player
                        .get_default_team()
                        .as_ref()
                        .and_then(|team| {
                            team.read()
                                .ok()
                                .map(|team| local_player.get_relationship_with_team(&team))
                        })
                        .unwrap_or(game_engine::common::game_common::Relationship::Neutral);

                    if include_in_campaign_side_row(is_friend, relationship) {
                        let score = player.get_score_keeper();
                        gather.total_buildings_built += score.get_total_buildings_built();
                        gather.total_buildings_destroyed += score.get_total_buildings_destroyed();
                        gather.total_buildings_lost += score.get_total_buildings_lost();
                        gather.total_money_earned += score.get_total_money_earned();
                        gather.total_money_spent += score.get_total_money_spent();
                        gather.total_units_built += score.get_total_units_built();
                        gather.total_units_destroyed += score.get_total_units_destroyed();
                        gather.total_units_lost += score.get_total_units_lost();
                        gather.side_icon = player
                            .get_player_template()
                            .map(|template| template.get_side_icon_image().to_string())
                            .unwrap_or_default();
                        color = player.get_player_color().to_argb_u32();
                        populate = true;
                    }
                }
            }
        }

        if populate {
            let mut label = format!("GUI:{}", side);
            if is_friend {
                label.push_str("Allies");
            } else {
                label.push_str("Enemies");
            }
            populate_side_info(
                state,
                &GameText::fetch(&label),
                &gather,
                player_count,
                color,
                receiving_manager,
            );
            player_count += 1;
        }
    }

    hide_windows(state, player_count, receiving_manager);
}

fn hide_windows(
    state: &mut ScoreScreenState,
    pos: i32,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    if !(0..MAX_SLOTS).contains(&pos) {
        return;
    }

    for i in pos..MAX_SLOTS {
        let name = format!("ScoreScreen.wnd:StaticTextPlayer{}", i);
        hide_window(&find_child(&state.parent, &name), true, receiving_manager);
        let name = format!("ScoreScreen.wnd:StaticTextObserver{}", i);
        hide_window(&find_child(&state.parent, &name), true, receiving_manager);
        let name = format!("ScoreScreen.wnd:StaticTextUnitsBuilt{}", i);
        hide_window(&find_child(&state.parent, &name), true, receiving_manager);
        let name = format!("ScoreScreen.wnd:StaticTextUnitsLost{}", i);
        hide_window(&find_child(&state.parent, &name), true, receiving_manager);
        let name = format!("ScoreScreen.wnd:StaticTextUnitsDestroyed{}", i);
        hide_window(&find_child(&state.parent, &name), true, receiving_manager);
        let name = format!("ScoreScreen.wnd:StaticTextBuildingsBuilt{}", i);
        hide_window(&find_child(&state.parent, &name), true, receiving_manager);
        let name = format!("ScoreScreen.wnd:StaticTextBuildingsLost{}", i);
        hide_window(&find_child(&state.parent, &name), true, receiving_manager);
        let name = format!("ScoreScreen.wnd:StaticTextBuildingsDestroyed{}", i);
        hide_window(&find_child(&state.parent, &name), true, receiving_manager);
        let name = format!("ScoreScreen.wnd:StaticTextResources{}", i);
        hide_window(&find_child(&state.parent, &name), true, receiving_manager);
        let name = format!("ScoreScreen.wnd:GameWindowWinner{}", i);
        hide_window(&find_child(&state.parent, &name), true, receiving_manager);
    }
}

fn set_observer_windows(
    state: &mut ScoreScreenState,
    player: &Player,
    index: i32,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    if !(0..MAX_SLOTS).contains(&index) {
        return;
    }

    let color = 0xffffffffu32;
    let name = format!("ScoreScreen.wnd:StaticTextPlayer{}", index);
    if let Some(win) = find_child(&state.parent, &name) {
        set_text(&win, player.get_player_display_name());
        let _ = win.borrow_mut().hide(false, receiving_manager);
        set_text_color(&win, color);
    }

    let name = format!("ScoreScreen.wnd:StaticTextObserver{}", index);
    hide_window(&find_child(&state.parent, &name), false, receiving_manager);

    for field in [
        "StaticTextUnitsBuilt",
        "StaticTextUnitsLost",
        "StaticTextUnitsDestroyed",
        "StaticTextBuildingsBuilt",
        "StaticTextBuildingsLost",
        "StaticTextBuildingsDestroyed",
        "StaticTextResources",
    ] {
        let name = format!("ScoreScreen.wnd:{}{}", field, index);
        hide_window(&find_child(&state.parent, &name), true, receiving_manager);
    }

    let name = format!("ScoreScreen.wnd:GameWindowWinner{}", index);
    let win = find_child(&state.parent, &name);
    hide_window(&win, false, receiving_manager);
    if let Some(template) = player.get_player_template() {
        set_window_image(&win, template.get_side_icon_image());
    }
}
