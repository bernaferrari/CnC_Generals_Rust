// Split from `gui/load_screen.rs` dump. Included by `load_screen/mod.rs`.

fn initialize_single_player_windows(
    wm: &mut WindowManager,
    runtime: &mut LoadScreenOperation<'_>,
) {
    with_single_player_load_screen_state(
        |state| *state = SinglePlayerLoadScreenState::default(),
        runtime,
    );
    with_window_video_manager(runtime.videos(), |manager| manager.init());

    set_window_text(wm, "SinglePlayerLoadScreen.wnd:Percent", "0%");
    hide_window(wm, "SinglePlayerLoadScreen.wnd:Percent", true);
    hide_window(wm, "SinglePlayerLoadScreen.wnd:ObjectivesWin", true);

    for line in 0..MAX_OBJECTIVE_LINES {
        set_window_text(
            wm,
            &format!("SinglePlayerLoadScreen.wnd:StaticTextLine{line}"),
            "",
        );
    }

    for cameo in 0..4 {
        hide_window(
            wm,
            &format!("SinglePlayerLoadScreen.wnd:StaticTextCameoText{cameo}"),
            true,
        );
    }

    let movie_label = {
        let mut movie_label = None;
        if let Some(mission) = runtime.campaign().get_current_mission().cloned() {
            let text = single_player_mission_text(&mission);
            with_single_player_load_screen_state(
                |state| {
                    state.mission_text = text.clone();
                    state.current_objective_line = 0;
                    state.current_objective_width_offset = 0;
                    state.current_objective_line_character = 0;
                    state.finished_objective_text = false;
                },
                runtime,
            );
            for unit in 0..MAX_DISPLAYED_UNITS {
                set_window_text(
                    wm,
                    &format!("SinglePlayerLoadScreen.wnd:StaticTextCameoText{unit}"),
                    &text.unit_descriptions[unit],
                );
            }
            set_window_text(
                wm,
                "SinglePlayerLoadScreen.wnd:StaticTextCameoText3",
                &text.location,
            );
            movie_label = (!mission.movie_label.trim().is_empty())
                .then(|| mission.movie_label.trim().to_string());
        }
        movie_label
    };

    // C++ returns before the authored image/audio setup when its movie stream
    // cannot be opened.  Keep an absent mission/movie equally inert instead of
    // manufacturing a fallback prelude.
    let Some(movie_label) = movie_label else {
        return;
    };

    if !play_single_player_movie(
        wm,
        "SinglePlayerLoadScreen.wnd:ParentSinglePlayerLoadScreen",
        &movie_label,
        runtime,
    ) {
        with_single_player_load_screen_state(
            |state| {
                state.prelude_state = LoadScreenPreludeState::Failed;
            },
            runtime,
        );
        return;
    }

    apply_single_player_campaign_images(wm, runtime.campaign());
    with_single_player_load_screen_state(
        |state| {
            state.movie_label = movie_label;
            state.movie_prelude_active = true;
            state.prelude_state = LoadScreenPreludeState::Movie;
        },
        runtime,
    );
}

fn apply_single_player_campaign_images(
    wm: &mut WindowManager,
    campaign_manager: &crate::gui::campaign_manager::CampaignManager,
) {
    let Some(campaign) = campaign_manager.get_current_campaign() else {
        return;
    };
    let Some((background, progress)) = single_player_campaign_images(&campaign.name) else {
        return;
    };

    set_window_image(
        wm,
        "SinglePlayerLoadScreen.wnd:ParentSinglePlayerLoadScreen",
        0,
        background,
        true,
    );
    set_window_image(
        wm,
        "SinglePlayerLoadScreen.wnd:ProgressLoad",
        6,
        progress,
        false,
    );
}

fn with_single_player_load_screen_state<R>(
    f: impl FnOnce(&mut SinglePlayerLoadScreenState) -> R,
    runtime: &mut LoadScreenOperation<'_>,
) -> R {
    f(&mut runtime.state.single_player)
}

fn finish_single_player_load_screen_audio_prelude(runtime: &mut LoadScreenOperation<'_>) {
    // C++ LoadScreen.cpp:532-533 `// PULLED FROM THE MISSION DISK` — the movie
    // loop never calls `moveWindows` (the only BriefingVoice caller at :217-220).
    // After the movie / VoiceLength delay, only `LoadScreenAmbient` plays (:590).
    let ambient_handle = add_audio_event("LoadScreenAmbient", runtime);
    with_single_player_load_screen_state(
        |state| {
            state.briefing_voice_played = false;
            state.briefing_voice_handle = 0;
            state.ambient_loop_handle = ambient_handle;
        },
        runtime,
    );
}

fn single_player_prelude_outcome(state: LoadScreenPreludeState) -> LoadScreenPreludeOutcome {
    match state {
        LoadScreenPreludeState::NotRequired => LoadScreenPreludeOutcome::NotRequired,
        LoadScreenPreludeState::Complete => LoadScreenPreludeOutcome::Complete,
        LoadScreenPreludeState::Failed => LoadScreenPreludeOutcome::Failed,
        LoadScreenPreludeState::Skipped => LoadScreenPreludeOutcome::Skipped,
        LoadScreenPreludeState::Movie => {
            LoadScreenPreludeOutcome::Complete
        }
    }
}

fn complete_single_player_load_screen_prelude(
    wm: &mut WindowManager,
    outcome: LoadScreenPreludeOutcome,
    runtime: &mut LoadScreenOperation<'_>,
) {
    let should_play_audio = with_single_player_load_screen_state(
        |state| {
            if state.prelude_state == LoadScreenPreludeState::Failed {
                return false;
            }
            state.prelude_state = match outcome {
                LoadScreenPreludeOutcome::Complete => LoadScreenPreludeState::Complete,
                LoadScreenPreludeOutcome::Skipped => LoadScreenPreludeState::Skipped,
                LoadScreenPreludeOutcome::Failed => LoadScreenPreludeState::Failed,
                LoadScreenPreludeOutcome::NotRequired => LoadScreenPreludeState::NotRequired,
            };
            state.movie_prelude_active = false;
            state.movie_label.clear();
            matches!(
                outcome,
                LoadScreenPreludeOutcome::Complete | LoadScreenPreludeOutcome::Skipped
            )
        },
        runtime,
    );

    hide_window(wm, "SinglePlayerLoadScreen.wnd:Percent", true);
    if should_play_audio {
        finish_single_player_load_screen_audio_prelude(runtime);
    }
}

fn advance_single_player_load_screen_prelude(
    wm: &mut WindowManager,
    runtime: &mut LoadScreenOperation<'_>,
) -> LoadScreenPreludeStep {
    let (prelude_state, movie_label) = with_single_player_load_screen_state(
        |state| {
            (
                state.prelude_state,
                state.movie_label.clone(),
            )
        },
        runtime,
    );

    match prelude_state {
        LoadScreenPreludeState::NotRequired
        | LoadScreenPreludeState::Complete
        | LoadScreenPreludeState::Failed
        | LoadScreenPreludeState::Skipped => {
            LoadScreenPreludeStep::Finished(single_player_prelude_outcome(prelude_state))
        }
        LoadScreenPreludeState::Movie => {
            with_window_video_manager(runtime.videos(), |manager| manager.update());
            if is_single_player_movie_playing(&movie_label, runtime) {
                LoadScreenPreludeStep::Pending(LOAD_SCREEN_PRELUDE_MOVIE_IDLE_INTERVAL)
            } else {
                complete_single_player_load_screen_prelude(
                    wm,
                    LoadScreenPreludeOutcome::Complete,
                    runtime,
                );
                LoadScreenPreludeStep::Finished(LoadScreenPreludeOutcome::Complete)
            }
        }
    }
}

