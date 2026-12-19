fn finalize_single_player_init(effects: &mut WindowEventEffects<'_>) {
    // C++ finishSinglePlayerInit: freeMessageResources before destroying BlankWindow.
    effects.ui_mut().free_message_resources();
    if let Some(blank) = effects.score_screen_mut().blank_layout.take() {
        effects
            .with_manager(|manager, effects| blank.borrow_mut().destroy_windows(manager, effects));
    }

    if let Some(parent) = effects.score_screen().parent.clone().as_ref() {
        let _ = effects.with_manager(|manager, effects| manager.activate_window(parent));
    }

    effects.with_manager(|manager, effects| {
        hide_window(&effects.score_screen().button_ok.clone(), false, manager)
    });
    effects.with_manager(|manager, effects| {
        hide_window(
            &effects.score_screen().button_continue.clone(),
            false,
            manager,
        )
    });
    effects.with_manager(|manager, effects| {
        hide_window(
            &effects.score_screen().text_entry_chat.clone(),
            true,
            manager,
        )
    });
    effects.with_manager(|manager, effects| {
        hide_window(&effects.score_screen().button_emote.clone(), true, manager)
    });
    effects.with_manager(|manager, effects| {
        hide_window(&effects.score_screen().listbox_chat.clone(), true, manager)
    });
    effects.with_manager(|manager, effects| {
        hide_window(
            &effects.score_screen().listbox_academy.clone(),
            true,
            manager,
        )
    });
    effects.with_manager(|manager, effects| {
        hide_window(
            &effects.score_screen().static_text_academy_title.clone(),
            true,
            manager,
        )
    });
    effects.with_manager(|manager, effects| {
        hide_window(
            &effects.score_screen().chat_box_border.clone(),
            true,
            manager,
        )
    });
    effects.with_manager(|manager, effects| {
        hide_window(
            &effects.score_screen().button_buddies.clone(),
            true,
            manager,
        )
    });

    if let Some(campaign) = effects
        .campaign_manager
        .as_deref()
        .and_then(CampaignManager::get_current_campaign)
    {
        if !campaign.is_challenge_campaign() {
            effects.with_manager(|manager, effects| {
                manager.transition_set_group("ScoreScreenShow", false, None)
            });
        }
    }
}

fn maybe_start_final_victory_movie(effects: &mut WindowEventEffects<'_>) -> bool {
    let Some(movie_name) = effects
        .score_screen_mut()
        .pending_final_victory_movie
        .take()
    else {
        return false;
    };

    if play_script_display_movie(effects.script_display(), &movie_name) {
        {
            let value = true;
            effects.score_screen_mut().waiting_for_final_victory_movie = value
        };
        return true;
    }

    false
}

fn final_victory_movie_to_queue(campaign: &Campaign, use_low_res_movies: bool) -> Option<String> {
    let final_movie = campaign.get_final_victory_movie().trim();
    if final_movie.is_empty() || use_low_res_movies {
        return None;
    }

    Some(final_movie.to_string())
}

fn update_final_victory_movie_wait(effects: &mut WindowEventEffects<'_>) {
    if !effects
        .score_screen()
        .waiting_for_final_victory_movie
        .clone()
    {
        return;
    }

    if is_script_display_movie_playing(effects.script_display()) {
        return;
    }

    {
        let value = false;
        effects.score_screen_mut().waiting_for_final_victory_movie = value
    };
    finalize_single_player_init(effects);
}

/// C++ `GameState::missionSave` (GameState.cpp:616-618):
/// `desc.format(TheGameText->fetch("GUI:MissionSave"), campaignLabel, missionNumber)`.
fn format_mission_save_description(
    format: &str,
    campaign_label: &str,
    mission_number: i32,
) -> String {
    let mut out = String::with_capacity(format.len() + campaign_label.len() + 8);
    let mut chars = format.chars().peekable();
    let mut used_s = false;
    let mut used_d = false;
    while let Some(ch) = chars.next() {
        if ch != '%' {
            out.push(ch);
            continue;
        }
        match chars.peek().copied() {
            Some('%') => {
                chars.next();
                out.push('%');
            }
            Some('s') | Some('S') => {
                chars.next();
                out.push_str(campaign_label);
                used_s = true;
            }
            Some('d') | Some('i') | Some('u') => {
                chars.next();
                out.push_str(&mission_number.to_string());
                used_d = true;
            }
            Some('l') => {
                chars.next();
                if matches!(chars.peek().copied(), Some('s') | Some('S')) {
                    chars.next();
                    out.push_str(campaign_label);
                    used_s = true;
                } else {
                    out.push('%');
                    out.push('l');
                }
            }
            Some(_) | None => out.push('%'),
        }
    }
    if !used_s && !used_d {
        if !campaign_label.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(campaign_label);
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&mission_number.to_string());
    }
    out
}

/// Localized between-mission save description (not `GUI:AutoSave`).
fn current_mission_save_description(manager: &CampaignManager) -> String {
    let mission_number = manager.get_current_mission_number().unwrap_or(0) + 1;
    let campaign_label = manager
        .get_current_campaign()
        .map(|campaign| {
            let (text, exists) = GameText::fetch_with_exists(&campaign.campaign_name_label);
            if exists && !text.is_empty() {
                text
            } else if !campaign.campaign_name_label.is_empty() {
                campaign.campaign_name_label.clone()
            } else {
                campaign.name.clone()
            }
        })
        .unwrap_or_default();
    let (format, _) = GameText::fetch_with_exists("GUI:MissionSave");
    format_mission_save_description(&format, &campaign_label, mission_number)
}

fn show_game_saved_text(effects: &mut WindowEventEffects<'_>) {
    effects.with_manager(|manager, effects| {
        hide_window(
            &effects.score_screen().static_text_game_saved.clone(),
            false,
            manager,
        )
    });
}

/// Resume the same score screen after Main writes the mission checkpoint and
/// delivers the normal save feedback. C++ ScoreScreen.cpp:880-882, 911-926.
pub fn complete_mission_checkpoint(
    score_parent: &std::rc::Weak<RefCell<GameWindow>>,
    saved: bool,
    effects: &mut WindowEventEffects<'_>,
) {
    let state = effects.score_screen_mut();
    let same_layout = state.parent.as_ref().is_some_and(|parent| {
        Rc::as_ptr(parent) == score_parent.as_ptr()
    });
    if !same_layout || !std::mem::take(&mut state.waiting_for_mission_checkpoint) {
        return;
    }
    let layout = state
        .parent
        .as_ref()
        .and_then(|parent| parent.borrow().get_layout());
    if saved {
        show_game_saved_text(effects);
    }
    finalize_single_player_init(effects);
    update_score_screen_music(effects);
    if let Some(layout) = layout {
        effects.with_manager(|manager, _effects| {
            populate_owned_academy_widgets(&layout.borrow(), manager)
        });
    }
}

fn finish_single_player_init(
    effects: &mut WindowEventEffects<'_>,
    mut native: Option<&mut native::CampaignUpdate>,
) {
    let Some(victorious) = effects
        .campaign_manager
        .as_deref()
        .map(|manager| manager.is_victorious())
    else {
        return;
    };
    // Definition strings are immutable presentation inputs. End both the campaign
    // loan and definition-store lock before delivering window/audio callbacks.
    let challenge_presentation = effects.campaign_manager.as_deref().and_then(|manager| {
        if !manager.get_current_campaign()?.is_challenge_campaign() {
            return None;
        }
        let mission = manager.get_current_mission()?;
        let generals = effects.challenge_generals();
        let general = generals.general_by_general_name(&mission.general_name)?;
        let (header_key, image, remarks, sound) = if victorious {
            (
                "GUI:ChallengeWinText",
                general.image_defeated(),
                general.string_defeated(),
                general.win_sound(),
            )
        } else {
            (
                "GUI:ChallengeLossText",
                general.image_victorious(),
                general.string_victorious(),
                general.loss_sound(),
            )
        };
        Some((
            image.unwrap_or_default().to_string(),
            GameText::fetch(header_key).replace("%s", &GameText::fetch(&mission.general_name)),
            GameText::fetch(remarks),
            sound.to_string(),
        ))
    });
    if let Some((image, header, remarks, sound)) = challenge_presentation {
        if let Some(report) = native.as_deref_mut() {
            report.challenge = Some((header.clone(), remarks.clone()));
        }
        effects.with_manager(|manager, effects| {
            let state = effects.score_screen_mut();
            display_challenge_win_loss(state, &image, &header, &remarks, manager)
        });
        effects.play_menu_audio(&sound);
    }

    if victorious {
        // Complete the campaign phase before borrowing score/window state.
        // These are immutable definition/description observations; none of the
        // intervening text/flag writes can invoke a campaign callback.
        let (next_map, completed_campaign, completed_difficulty, mission_description) = {
            let Some(manager) = effects.campaign_manager.as_deref_mut() else {
                return;
            };
            let _ = manager.goto_next_mission();
            (
                manager.get_current_map().unwrap_or_default(),
                manager.get_current_campaign().cloned(),
                manager.get_game_difficulty(),
                current_mission_save_description(manager),
            )
        };

        if next_map.is_empty() {
            if let Some(button_continue) = effects.score_screen().button_continue.clone().as_ref() {
                set_text(button_continue, &GameText::fetch("GUI:EndCampaign"));
            }
            {
                let value = true;
                effects.score_screen_mut().button_is_finish_campaign = value
            };

            let mut stats = SkirmishBattleHonors::new();
            if let Some(campaign) = completed_campaign.as_ref() {
                let difficulty = completed_difficulty;
                let difficulty_index = match difficulty {
                    CampaignDifficulty::Easy => 0,
                    CampaignDifficulty::Normal => 1,
                    CampaignDifficulty::Hard => 2,
                };
                match campaign.name.as_str() {
                    name if name.eq_ignore_ascii_case("usa") => {
                        stats.set_usa_campaign_complete(difficulty_index);
                        stats.set_honors(BATTLE_HONOR_CAMPAIGN_USA as i32);
                    }
                    name if name.eq_ignore_ascii_case("china") => {
                        stats.set_china_campaign_complete(difficulty_index);
                        stats.set_honors(BATTLE_HONOR_CAMPAIGN_CHINA as i32);
                    }
                    name if name.eq_ignore_ascii_case("gla") => {
                        stats.set_gla_campaign_complete(difficulty_index);
                        stats.set_honors(BATTLE_HONOR_CAMPAIGN_GLA as i32);
                    }
                    _ => {}
                }
                let upper = campaign.name.to_ascii_uppercase();
                if let Some(index) = upper
                    .strip_prefix("CHALLENGE_")
                    .and_then(|value| value.parse::<usize>().ok())
                {
                    stats.set_challenge_campaign_complete(index, difficulty_index);
                    stats.set_honors(BATTLE_HONOR_CHALLENGE_MODE as i32);
                }
            }
            let _ = stats.write();

            effects.with_manager(|manager, effects| {
                hide_window(&effects.score_screen().button_ok.clone(), true, manager)
            });
            effects.with_manager(|manager, effects| {
                hide_window(
                    &effects.score_screen().button_continue.clone(),
                    true,
                    manager,
                )
            });
            effects.with_manager(|manager, effects| {
                hide_window(
                    &effects.score_screen().text_entry_chat.clone(),
                    true,
                    manager,
                )
            });
            effects.with_manager(|manager, effects| {
                hide_window(&effects.score_screen().button_emote.clone(), true, manager)
            });
            effects.with_manager(|manager, effects| {
                hide_window(&effects.score_screen().listbox_chat.clone(), true, manager)
            });
            effects.with_manager(|manager, effects| {
                hide_window(
                    &effects.score_screen().listbox_academy.clone(),
                    true,
                    manager,
                )
            });
            effects.with_manager(|manager, effects| {
                hide_window(
                    &effects.score_screen().static_text_academy_title.clone(),
                    true,
                    manager,
                )
            });
            effects.with_manager(|manager, effects| {
                hide_window(
                    &effects.score_screen().chat_box_border.clone(),
                    true,
                    manager,
                )
            });
            effects.with_manager(|manager, effects| {
                hide_window(
                    &effects.score_screen().button_buddies.clone(),
                    true,
                    manager,
                )
            });

            if let Some(campaign) = effects
                .campaign_manager
                .as_deref()
                .and_then(|manager| manager.get_current_campaign())
            {
                {
                    let value = final_victory_movie_to_queue(campaign, prefers_low_res_movies());
                    effects.score_screen_mut().pending_final_victory_movie = value
                };
            }

            if maybe_start_final_victory_movie(effects) {
                return;
            }
        } else {
            if let Some(button_continue) = effects.score_screen().button_continue.clone().as_ref() {
                set_text(button_continue, &GameText::fetch("GUI:SaveAndContinue"));
            }
            // ScoreScreen.cpp:880 calls missionSave after advancing the campaign.
            if effects.input_authority()
                == crate::core::game_client::ClientInputAuthority::NativeHosted
            {
                let state = effects
                    .campaign_manager
                    .as_deref()
                    .expect("native ScoreScreen requires its receiving campaign")
                    .capture_logic_chunk_state();
                if let Some(report) = native {
                    report.checkpoint = Some(CampaignCheckpoint {
                        next_map,
                        description: mission_description,
                        state,
                    });
                    return;
                }
                let score = effects.score_screen_mut();
                let score_parent =
                    Rc::downgrade(score.parent.as_ref().expect("native ScoreScreen parent"));
                score.waiting_for_mission_checkpoint = true;
                // The original synchronous missionSave returns before showing these controls.
                effects.with_manager(|manager, effects| {
                    let score = effects.score_screen();
                    hide_window(&score.button_ok, true, manager);
                    hide_window(&score.button_continue, true, manager);
                    hide_window(&score.static_text_game_saved, true, manager);
                });
                effects.request_from_wnd_menu(QueuedMenuHostRequest::from_wnd_campaign_checkpoint(
                    CampaignCheckpoint {
                        next_map,
                        description: mission_description,
                        state,
                    },
                    score_parent,
                ));
                return;
            }
        }
    } else {
        if let Some(button_continue) = effects.score_screen().button_continue.clone().as_ref() {
            set_text(button_continue, &GameText::fetch("GUI:Retry"));
        }
    }

    finalize_single_player_init(effects);
}
