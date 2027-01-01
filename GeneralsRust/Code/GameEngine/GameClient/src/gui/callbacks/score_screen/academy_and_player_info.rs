/// Completed match advice owned by the receiving score-screen windows.
#[derive(Clone)]
pub struct ScoreScreenAcademySnapshot {
    pub end_frame: u32,
    pub show_advice: bool,
    pub advice: game_engine::common::rts::AcademyAdviceInfo,
    /// Complete receiving-session identity and display rows. Native layouts
    /// must never resolve these through the process Core PlayerList.
    pub player_roster: Option<Vec<ScoreScreenPlayerSnapshot>>,
    pub is_single_player: Option<bool>,
    pub is_skirmish: Option<bool>,
    /// Main's admitted difficulty for this session (0 easy, 1 medium, 2 hard,
    /// 3 brutal). A snapshot never consults another session's ScriptEngine.
    pub session_difficulty: Option<i32>,
    /// C++ Skirmish battle-honor decision captured from the receiving match.
    pub skirmish_outcome: Option<ScoreScreenSkirmishOutcome>,
    /// Replay mode and map must survive the world reset before score display.
    /// Some(false) is a solo replay, distinct from a live campaign.
    pub replay_multiplayer: Option<bool>,
    pub map_name: String,
    pub recorded_replay: Option<crate::gui::shell::replay_menu::ReplayMenuInputs>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScoreScreenSkirmishOutcome {
    pub sandbox: bool,
    pub allied_victory: bool,
    pub allied_defeat: bool,
    pub local_player_active: bool,
}

#[derive(Clone)]
pub struct ScoreScreenPlayerSnapshot {
    pub id: i32,
    pub player_name: String,
    pub display_name: String,
    pub side: String,
    pub base_side: String,
    pub color_argb: u32,
    pub side_icon: String,
    pub score_screen_image: String,
    pub is_local: bool,
    pub is_observer: bool,
    pub is_human: bool,
    pub is_neutral: bool,
    pub is_active: bool,
    pub has_objects: bool,
    pub list_in_score_screen: bool,
    pub relationship_to_local: game_engine::common::game_common::Relationship,
    pub rank_points: i32,
    pub score_keeper: game_engine::common::rts::score_keeper::ScoreKeeper,
}

fn score_screen_roster(
    parent: &Option<Rc<RefCell<GameWindow>>>,
) -> Option<Vec<ScoreScreenPlayerSnapshot>> {
    parent.as_ref().and_then(|window| {
        window
            .borrow()
            .get_user_data::<ScoreScreenAcademySnapshot>()
            .and_then(|snapshot| snapshot.player_roster.clone())
    })
}

pub(crate) fn bind_score_screen_snapshot(
    layout: &WindowLayout,
    snapshot: &ScoreScreenAcademySnapshot,
) {
    let parent_id = name_to_id("ScoreScreen.wnd:ParentScoreScreen");
    let advice_id = name_to_id("ScoreScreen.wnd:ListboxWarschoolAdvice");
    for root in layout.windows() {
        let mut targets = Vec::new();
        for id in [parent_id, advice_id] {
            if root.borrow().get_id() == id {
                targets.push(root.clone());
            } else if let Some(child) = root.borrow().find_child_by_id(id) {
                targets.push(child);
            }
        }
        for window in targets {
            window.borrow_mut().set_user_data(snapshot.clone());
        }
    }
}

/// Populate the actual receiving widgets from completed match data. This
/// remains valid after simulation reset has removed the legacy player roster.
fn populate_owned_academy_widgets(
    layout: &WindowLayout,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    let advice_id = name_to_id("ScoreScreen.wnd:ListboxWarschoolAdvice");
    let title_id = name_to_id("ScoreScreen.wnd:StaticTextWarSchool");
    let find = |id| {
        layout.windows().iter().find_map(|root| {
            if root.borrow().get_id() == id {
                Some(root.clone())
            } else {
                root.borrow().find_child_by_id(id)
            }
        })
    };
    let Some(listbox) = find(advice_id) else {
        return;
    };
    let Some(snapshot) = listbox
        .borrow()
        .get_user_data::<ScoreScreenAcademySnapshot>()
        .cloned()
    else {
        return;
    };
    let title = find(title_id);
    let title_bottom = title.as_ref().map(|title| {
        let title = title.borrow();
        title.get_screen_position().1 + title.get_size().1
    });
    let mut window = listbox.borrow_mut();
    let _ = window.hide(!snapshot.show_advice, receiving_manager);
    let font = window.get_font().cloned();
    let wrap_width = (window.get_size().0 - 7).max(1);
    let advice_y = window.get_screen_position().1;
    if let Some(widget) = window.list_box_mut() {
        widget.clear();
        if snapshot.show_advice {
            if let Some(bottom) = title_bottom {
                widget.set_content_top_inset((bottom - advice_y).max(0) as u32);
            }
            let mut heights = Vec::new();
            for key in snapshot
                .advice
                .advice
                .iter()
                .take(snapshot.advice.num_tips as usize)
                .filter(|key| !key.is_empty())
            {
                let text = GameText::fetch(key);
                let mut display = crate::gui::display_string::DisplayString::new();
                if let Some(font) = &font {
                    display.set_font(font);
                }
                display.set_word_wrap(wrap_width);
                display.set_text(text.clone());
                heights.push(display.get_size().1.max(1) as u32);
                widget.add_item(&text);
            }
            for (row, height) in heights.into_iter().enumerate() {
                widget.set_measured_row_height(row, height);
            }
        }
    }
    drop(window);
    if let Some(title) = title {
        let _ = title
            .borrow_mut()
            .hide(!snapshot.show_advice, receiving_manager);
    }
}

/// Validate the completed native match before any ScoreScreen init side effect.
pub fn validate_completed_score_snapshot(layout: &WindowLayout) -> Result<(), String> {
    let parent_id = name_to_id("ScoreScreen.wnd:ParentScoreScreen");
    let parent = layout.windows().iter().find_map(|root| {
        if root.borrow().get_id() == parent_id {
            Some(root.clone())
        } else {
            root.borrow().find_child_by_id(parent_id)
        }
    });
    let bound = parent.as_ref().is_some_and(|parent| {
        parent
            .borrow()
            .get_user_data::<ScoreScreenAcademySnapshot>()
            .is_some()
    });
    if bound {
        Ok(())
    } else {
        Err("native ScoreScreen requires its receiving completed-match snapshot".into())
    }
}

fn score_end_frame(parent: &Option<Rc<RefCell<GameWindow>>>) -> u32 {
    parent
        .as_ref()
        .and_then(|window| {
            window
                .borrow()
                .get_user_data::<ScoreScreenAcademySnapshot>()
                .map(|snapshot| snapshot.end_frame)
        })
        .unwrap_or_else(leftover_score_logic_frame)
}

// The native admission requires a bound completed-match snapshot. The
// remaining standalone Core clock dependency is tracked separately (hq-6v2cq8).
fn leftover_score_logic_frame() -> u32 {
    TheGameLogic::get_frame()
}

fn leftover_academy_from_live_notify(player: &Player) -> gamelogic::player::AcademyStats {
    let mut stats = player.get_academy_stats().clone();
    let researched_radar = player.has_radar() || player.get_radar_count() > 0;
    let generals_points = i32::try_from(player.get_sciences().len()).unwrap_or(0);
    stats.apply_live_notify_snapshot(
        researched_radar,
        generals_points,
        0,
        player.get_num_battle_plans_active() > 0,
    );
    stats
}

fn fill_academy_advice(listbox: &Rc<RefCell<GameWindow>>, player: &Player) {
    if listbox
        .borrow()
        .get_user_data::<ScoreScreenAcademySnapshot>()
        .is_some()
    {
        return;
    }
    let mut info = game_engine::common::rts::AcademyAdviceInfo::default();
    let stats = leftover_academy_from_live_notify(player);
    if !stats.calculate_academy_advice(&mut info) {
        return;
    }
    let mut listbox_ref = listbox.borrow_mut();
    let Some(widget) = listbox_ref.list_box_mut() else {
        return;
    };
    for i in 0..info.num_tips.max(0) as usize {
        if let Some(tip) = info.advice.get(i) {
            if !tip.is_empty() {
                widget.add_item(&GameText::fetch(tip));
            }
        }
    }
}

fn populate_player_info(
    state: &mut ScoreScreenState,
    player: &Player,
    pos: i32,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    session_port: Option<&dyn generals_presentation::client_ports::ClientUiCallbackPort>,
) {
    if !(0..MAX_SLOTS).contains(&pos) {
        return;
    }

    let color = player.get_player_color().to_argb_u32();
    let score = player.get_score_keeper();

    let name = format!("ScoreScreen.wnd:StaticTextPlayer{}", pos);
    if let Some(win) = find_child(&state.parent, &name) {
        if state.override_player_display_name {
            set_text(&win, &GameText::fetch("GUI:Player"));
        } else {
            set_text(&win, player.get_player_display_name());
        }
        let _ = win.borrow_mut().hide(false, receiving_manager);
        set_text_color(&win, color);
    }

    let name = format!("ScoreScreen.wnd:StaticTextObserver{}", pos);
    hide_window(&find_child(&state.parent, &name), true, receiving_manager);

    let fields = [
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
    ];

    for (field, value) in fields {
        let name = format!("ScoreScreen.wnd:{}{}", field, pos);
        if let Some(win) = find_child(&state.parent, &name) {
            set_text(&win, &format!("{}", value));
            set_text_color(&win, color);
            let _ = win.borrow_mut().hide(false, receiving_manager);
        }
    }
    if player.is_local_player() {
        if let Some(listbox) = state.listbox_academy.as_ref() {
            let _ = listbox.borrow_mut().hide(false, receiving_manager);
            hide_window(&state.static_text_academy_title, false, receiving_manager);
            let show_academy = if let Some(port) = session_port {
                port.is_in_skirmish_game() || port.is_in_multiplayer_game()
            } else {
                TheGameLogic::is_in_skirmish_game() || TheGameLogic::is_in_multiplayer_game()
            };
            if listbox
                .borrow()
                .get_user_data::<ScoreScreenAcademySnapshot>()
                .is_some()
                || show_academy
            {
                fill_academy_advice(listbox, player);
            }
        }
    }

    let name = format!("ScoreScreen.wnd:GameWindowWinner{}", pos);
    if let Some(win) = find_child(&state.parent, &name) {
        let _ = win.borrow_mut().hide(false, receiving_manager);
        if let Some(template) = player.get_player_template() {
            set_window_image(&Some(win), template.get_side_icon_image());
        }
    }

    if state.screen_type == ScoreScreenType::Skirmish && player.is_local_player() {
        let setup_handle = state.skirmish_lobby();

        let sandbox = {
            let setup = match setup_handle.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            setup.lobby().is_sandbox()
        };
        let victory = session_port
            .map(|port| port.is_local_allied_victory())
            .unwrap_or_else(TheVictoryConditions::is_local_allied_victory);
        let defeat = is_local_allied_defeat_like_cpp(player, session_port);
        // C++ ScoreScreen.cpp:1568-1576
        if should_skip_skirmish_honor_persist(sandbox, defeat, victory, player.is_player_active()) {
            return;
        }

        let mut stats = SkirmishBattleHonors::new();
        if victory {
            stats.set_wins(stats.get_wins() + 1);
            stats.set_win_streak(stats.get_win_streak() + 1);
            let best = stats.get_best_win_streak().max(stats.get_win_streak());
            stats.set_best_win_streak(best);
            let setup = setup_handle.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            update_skirmish_battle_honors(
                &mut stats,
                &player.get_side(),
                score,
                score_end_frame(&state.parent),
                setup.lobby(),
            );
            let mut challenge_medals = stats.get_challenge_medals();
            update_challenge_medals(&mut challenge_medals, setup.lobby());
            stats.set_challenge_medals(challenge_medals);
        } else {
            stats.set_losses(stats.get_losses() + 1);
            stats.set_win_streak(0);
        }
        let last_general = stats.get_last_general();
        stats.set_last_general(player.get_side().to_string());
        if last_general == stats.get_last_general() {
            stats.set_num_games_loyal(stats.get_num_games_loyal() + 1);
        } else {
            stats.set_num_games_loyal(0);
        }
        let _ = stats.write();
    }
}

fn populate_side_info(
    state: &mut ScoreScreenState,
    side: &str,
    gather: &ScoreGather,
    pos: i32,
    color: u32,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    if !(0..MAX_SLOTS).contains(&pos) {
        return;
    }

    let name = format!("ScoreScreen.wnd:StaticTextPlayer{}", pos);
    if let Some(win) = find_child(&state.parent, &name) {
        set_text(&win, side);
        set_text_color(&win, color);
        let _ = win.borrow_mut().hide(false, receiving_manager);
    }

    let name = format!("ScoreScreen.wnd:StaticTextObserver{}", pos);
    hide_window(&find_child(&state.parent, &name), true, receiving_manager);

    let fields = [
        ("StaticTextUnitsBuilt", gather.total_units_built),
        ("StaticTextUnitsLost", gather.total_units_lost),
        ("StaticTextUnitsDestroyed", gather.total_units_destroyed),
        ("StaticTextBuildingsBuilt", gather.total_buildings_built),
        ("StaticTextBuildingsLost", gather.total_buildings_lost),
        (
            "StaticTextBuildingsDestroyed",
            gather.total_buildings_destroyed,
        ),
        ("StaticTextResources", gather.total_money_earned),
    ];

    for (field, value) in fields {
        let name = format!("ScoreScreen.wnd:{}{}", field, pos);
        if let Some(win) = find_child(&state.parent, &name) {
            set_text(&win, &format!("{}", value));
            set_text_color(&win, color);
            let _ = win.borrow_mut().hide(false, receiving_manager);
        }
    }

    let name = format!("ScoreScreen.wnd:GameWindowWinner{}", pos);
    let win = find_child(&state.parent, &name);
    if let Some(side_icon) = (!gather.side_icon.is_empty()).then_some(gather.side_icon.as_str()) {
        hide_window(&win, false, receiving_manager);
        set_window_image(&win, side_icon);
    }
}
