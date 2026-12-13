// Split from `gui/load_screen.rs` dump. Included by `load_screen/mod.rs`.

use crate::display::DisplayInterface;

pub fn select_load_screen(request: LoadScreenRequest) -> Option<LoadScreenKind> {
    match request.mode {
        LoadScreenGameMode::Shell | LoadScreenGameMode::Replay => Some(LoadScreenKind::ShellGame),
        LoadScreenGameMode::SinglePlayer => {
            if request.loading_save_game || !request.has_current_campaign {
                Some(LoadScreenKind::ShellGame)
            } else if request.current_campaign_is_challenge {
                Some(LoadScreenKind::Challenge)
            } else {
                Some(LoadScreenKind::SinglePlayer)
            }
        }
        LoadScreenGameMode::Skirmish
        | LoadScreenGameMode::Lan
        | LoadScreenGameMode::Multiplayer => Some(LoadScreenKind::Multiplayer),
        LoadScreenGameMode::Internet => Some(LoadScreenKind::GameSpy),
        LoadScreenGameMode::None => None,
    }
}

pub fn descriptor_for_kind(kind: LoadScreenKind) -> LoadScreenDescriptor {
    match kind {
        LoadScreenKind::ShellGame => LoadScreenDescriptor {
            kind,
            layout: "Menus/ShellGameLoadScreen.wnd",
            root: "ShellGameLoadScreen.wnd:ParentShellGameLoadScreen",
            primary_progress: "ShellGameLoadScreen.wnd:ProgressLoad",
            progress_prefix: "ShellGameLoadScreen.wnd:ProgressLoad",
            slot_count: 0,
            uses_progress_fudge: false,
        },
        LoadScreenKind::SinglePlayer => LoadScreenDescriptor {
            kind,
            layout: "Menus/SinglePlayerLoadScreen.wnd",
            root: "SinglePlayerLoadScreen.wnd:ParentSinglePlayerLoadScreen",
            primary_progress: "SinglePlayerLoadScreen.wnd:ProgressLoad",
            progress_prefix: "SinglePlayerLoadScreen.wnd:ProgressLoad",
            slot_count: 0,
            uses_progress_fudge: true,
        },
        LoadScreenKind::Challenge => LoadScreenDescriptor {
            kind,
            layout: "Menus/ChallengeLoadScreen.wnd",
            root: "ChallengeLoadScreen.wnd:ParentChallengeLoadScreen",
            primary_progress: "ChallengeLoadScreen.wnd:ProgressLoad",
            progress_prefix: "ChallengeLoadScreen.wnd:ProgressLoad",
            slot_count: 0,
            uses_progress_fudge: true,
        },
        LoadScreenKind::Multiplayer => LoadScreenDescriptor {
            kind,
            layout: "Menus/MultiplayerLoadScreen.wnd",
            root: "MultiplayerLoadScreen.wnd:ParentMultiplayerLoadScreen",
            primary_progress: "MultiplayerLoadScreen.wnd:ProgressLoad0",
            progress_prefix: "MultiplayerLoadScreen.wnd:ProgressLoad",
            slot_count: MAX_LOAD_SCREEN_SLOTS,
            uses_progress_fudge: false,
        },
        LoadScreenKind::GameSpy => LoadScreenDescriptor {
            kind,
            layout: "Menus/GameSpyLoadScreen.wnd",
            root: "GameSpyLoadScreen.wnd:ParentMultiplayerLoadScreen",
            primary_progress: "GameSpyLoadScreen.wnd:ProgressLoad0",
            progress_prefix: "GameSpyLoadScreen.wnd:ProgressLoad",
            slot_count: MAX_LOAD_SCREEN_SLOTS,
            uses_progress_fudge: false,
        },
        LoadScreenKind::MapTransfer => LoadScreenDescriptor {
            kind,
            layout: "Menus/MapTransferScreen.wnd",
            root: "MapTransferScreen.wnd:ParentMapTransferScreen",
            primary_progress: "MapTransferScreen.wnd:ProgressLoad0",
            progress_prefix: "MapTransferScreen.wnd:ProgressLoad",
            slot_count: MAX_LOAD_SCREEN_SLOTS,
            uses_progress_fudge: false,
        },
    }
}

pub fn transformed_progress_percent(descriptor: LoadScreenDescriptor, raw_percent: f32) -> f32 {
    if descriptor.uses_progress_fudge {
        (raw_percent + FRAME_FUDGE_ADD) / FRAME_FUDGE_SCALE
    } else {
        raw_percent
    }
}

pub(crate) fn init_load_screen_with_state(
    kind: LoadScreenKind,
    context: &LoadScreenInitContext,
    mut presentation_pump: Option<&mut LoadScreenPresentationPump<'_>>,
    runtime: &mut LoadScreenOperation<'_>,
) -> Result<bool, String> {
    let windows = runtime.windows;
    let descriptor = descriptor_for_kind(kind);
    let prepared = windows.with_manager(|wm| {
        if wm
            .create_layout_with_windows(descriptor.layout, &mut runtime.effects)
            .is_err()
        {
            return None;
        }
        if let Some(root) = wm.find_window_by_name(descriptor.root) {
            let mut root = root.borrow_mut();
            let _ = root.hide(false, wm);
            let _ = root.bring_to_front();
        }
        initialize_progress_windows(wm, descriptor, &mut runtime.effects);
        Some(initialize_kind_windows(
            wm,
            descriptor.kind,
            context,
            runtime,
        ))
    });
    runtime.complete_callbacks();
    let Some(hold_legal) = prepared else {
        return Ok(false);
    };
    if hold_legal {
        run_shell_game_legal_hold_with_pump(presentation_pump.as_deref_mut(), runtime)?;
        *runtime.first_load = false;
        #[cfg(not(target_arch = "wasm32"))]
        windows.with_manager(|wm| hide_window(wm, "ShellGameLoadScreen.wnd:ProgressLoad", false));
    }
    Ok(true)
}

/// Result of one pre-map step. The event-loop owner retains the start request
/// while Pending and delivers native events before calling again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadScreenPreludeStepResult {
    Pending {
        retry_after: Duration,
        presentation_needed: bool,
    },
    Finished {
        outcome: LoadScreenPreludeOutcome,
        presentation_needed: bool,
    },
}

/// Hand movie advancement to the nonblocking driver before the first Loading tick.
pub fn begin_nonblocking_load_screen_prelude(
    kind: LoadScreenKind,
    runtime: &mut LoadScreenOperation<'_>,
) {
    let movie = match kind {
        LoadScreenKind::SinglePlayer => {
            with_single_player_load_screen_state(|state| state.movie_label.clone(), runtime)
        }
        LoadScreenKind::Challenge => {
            with_challenge_load_screen_state(|state| state.background_movie_label.clone(), runtime)
        }
        _ => return,
    };
    with_window_video_manager(runtime.videos(), |manager| manager.hold_load_movie(&movie));
}

pub fn advance_load_screen_prelude(
    kind: LoadScreenKind,
    focused: bool,
    runtime: &mut LoadScreenOperation<'_>,
) -> LoadScreenPreludeStepResult {
    advance_load_screen_prelude_with_pump(kind, focused, None, runtime)
        .expect("no presentation recipient in non-pump adapter")
}

pub fn advance_load_screen_prelude_with_pump(
    kind: LoadScreenKind,
    focused: bool,
    mut presentation_pump: Option<&mut LoadScreenPresentationPump<'_>>,
    runtime: &mut LoadScreenOperation<'_>,
) -> Result<LoadScreenPreludeStepResult, String> {
    let windows = runtime.windows;
    Ok({
        use super::window_video_manager::{LoadMovieAction, LoadMovieStep};
        let (state, movie) = match kind {
            LoadScreenKind::SinglePlayer => with_single_player_load_screen_state(
                |state| (state.prelude_state, state.movie_label.clone()),
                runtime,
            ),
            LoadScreenKind::Challenge => with_challenge_load_screen_state(
                |state| (state.prelude_state, state.background_movie_label.clone()),
                runtime,
            ),
            _ => {
                return Ok(LoadScreenPreludeStepResult::Finished {
                    outcome: LoadScreenPreludeOutcome::NotRequired,
                    presentation_needed: false,
                });
            }
        };
        clear_load_screen_cursor_tooltip(runtime);
        if state != LoadScreenPreludeState::Movie {
            let step = windows.with_manager(|wm| match kind {
                LoadScreenKind::SinglePlayer => {
                    advance_single_player_load_screen_prelude(wm, runtime)
                }
                LoadScreenKind::Challenge => advance_challenge_load_screen_prelude(wm, runtime),
                _ => unreachable!(),
            });
            // The low-memory/voice-delay loop has its own clock-driven progress.
            let presentation_needed = state == LoadScreenPreludeState::VoiceDelay;
            return Ok(match step {
                LoadScreenPreludeStep::Pending(retry_after) => {
                    LoadScreenPreludeStepResult::Pending {
                        retry_after,
                        presentation_needed,
                    }
                }
                LoadScreenPreludeStep::Finished(outcome) => LoadScreenPreludeStepResult::Finished {
                    outcome,
                    presentation_needed,
                },
            });
        }
        let frame_count_before = with_window_video_manager(runtime.videos(), |manager| {
            manager
                .movie_progress(&movie)
                .map(|progress| progress.frame_count)
        });
        let action = if focused {
            LoadMovieAction::Present
        } else if kind == LoadScreenKind::SinglePlayer {
            LoadMovieAction::Skip
        } else {
            LoadMovieAction::AdvanceHidden
        };
        let step = with_window_video_manager(runtime.videos(), |manager| {
            manager.advance_load_movie(&movie, action)
        });
        let (outcome, presentation_needed) = match step {
            LoadMovieStep::Waiting => {
                return Ok(LoadScreenPreludeStepResult::Pending {
                    retry_after: LOAD_SCREEN_PRELUDE_MOVIE_IDLE_INTERVAL,
                    presentation_needed: false,
                });
            }
            LoadMovieStep::Skipped => (Some(LoadScreenPreludeOutcome::Skipped), false),
            LoadMovieStep::Complete => (Some(LoadScreenPreludeOutcome::Complete), false),
            LoadMovieStep::Advanced {
                frame_index,
                completed,
                presented,
            } => {
                if presented {
                    if let Some(frame_count) = frame_count_before {
                        update_movie_prelude_progress(kind, frame_index, frame_count, runtime);
                    }
                }
                if kind == LoadScreenKind::Challenge && presented {
                    let previous =
                        with_challenge_load_screen_state(|state| state.current_frame, runtime);
                    windows.with_manager(|wm| {
                        activate_challenge_pieces_through_windows(
                            wm,
                            previous,
                            frame_index,
                            runtime,
                        )
                    });
                    // LoadScreen.cpp updates the portrait and VS streams after
                    // activating their windows, before drawing this frame. The
                    // prelude owns the background and holds it paused here.
                    with_window_video_manager(runtime.videos(), |manager| manager.update());
                    with_challenge_load_screen_state(
                        |state| state.current_frame = frame_index,
                        runtime,
                    );
                }
                (
                    completed.then_some(LoadScreenPreludeOutcome::Complete),
                    presented,
                )
            }
        };
        if let Some(outcome) = outcome {
            // Present the last decoded frame before releasing the campaign buffer.
            // The original loop draws that frame before its stream-close postlude.
            if presentation_needed {
                pump_load_screen_prelude_presentation_with_pump(
                    kind,
                    presentation_pump.as_deref_mut(),
                    runtime,
                )?;
            }
            with_window_video_manager(runtime.videos(), |manager| {
                manager.finish_load_movie(
                    &movie,
                    kind == LoadScreenKind::SinglePlayer,
                    outcome == LoadScreenPreludeOutcome::Complete,
                )
            });
            if kind == LoadScreenKind::SinglePlayer {
                // This final static-background draw is outside the focus gate and
                // precedes hiding the percentage and starting ambient audio.
                pump_load_screen_presentation(presentation_pump.as_deref_mut(), runtime)?;
            }
            gamelogic::system::game_logic::set_fp_mode();
            match kind {
                LoadScreenKind::SinglePlayer => windows.with_manager(|wm| {
                    complete_single_player_load_screen_prelude(wm, outcome, runtime)
                }),
                LoadScreenKind::Challenge => {
                    complete_challenge_load_screen_prelude(outcome, runtime)
                }
                _ => unreachable!(),
            }
            LoadScreenPreludeStepResult::Finished {
                outcome,
                presentation_needed: false,
            }
        } else {
            LoadScreenPreludeStepResult::Pending {
                retry_after: LOAD_SCREEN_PRELUDE_MOVIE_IDLE_INTERVAL,
                presentation_needed,
            }
        }
    })
}

fn update_movie_prelude_progress(
    kind: LoadScreenKind,
    frame_index: i32,
    frame_count: i32,
    runtime: &mut LoadScreenOperation<'_>,
) {
    let windows = runtime.windows;
    let progress_update_count = (frame_count / FRAME_FUDGE_ADD as i32).max(1);
    if frame_index.rem_euclid(progress_update_count) != 0 {
        return;
    }
    let shifted_percent =
        ((frame_index / progress_update_count) - FRAME_FUDGE_ADD as i32 + 2).min(0);
    let percent = ((shifted_percent + FRAME_FUDGE_ADD as i32) as f32 / 1.3).floor();
    windows.with_manager(|wm| {
        let progress_window = descriptor_for_kind(kind).primary_progress;
        set_progress_window(wm, progress_window, percent, &mut runtime.effects);
        if kind == LoadScreenKind::SinglePlayer {
            set_window_text(
                wm,
                "SinglePlayerLoadScreen.wnd:Percent",
                &format!("{percent:.0}%"),
            );
        }
    });
}

pub fn pump_load_screen_prelude_presentation(
    kind: LoadScreenKind,
    runtime: &mut LoadScreenOperation<'_>,
) {
    pump_load_screen_prelude_presentation_with_pump(kind, None, runtime)
        .expect("no presentation recipient in non-pump adapter");
}

pub fn pump_load_screen_prelude_presentation_with_pump(
    kind: LoadScreenKind,
    mut presentation_pump: Option<&mut LoadScreenPresentationPump<'_>>,
    runtime: &mut LoadScreenOperation<'_>,
) -> Result<(), String> {
    finish_load_screen_update(presentation_pump.as_deref_mut(), runtime)?;
    if kind == LoadScreenKind::Challenge {
        pump_challenge_load_screen_audio(runtime);
    }

    Ok(())
}

/// Run the C++ campaign/Challenge `LoadScreen::init` prelude before the map
/// initializer starts.  This deliberately pumps only the already-installed
/// WindowManager/display callback and FP mode; it never re-enters winit or the
/// platform event loop from a synchronous map-start call.

pub fn run_load_screen_prelude(
    kind: LoadScreenKind,
    runtime: &mut LoadScreenOperation<'_>,
) -> LoadScreenPreludeOutcome {
    run_load_screen_prelude_with_pump(kind, LOAD_SCREEN_PRELUDE_MAX_PUMPS, None, runtime)
        .expect("no presentation recipient in non-pump adapter")
}

pub fn run_load_screen_prelude_with_pump(
    kind: LoadScreenKind,
    max_pumps: usize,
    mut presentation_pump: Option<&mut LoadScreenPresentationPump<'_>>,
    runtime: &mut LoadScreenOperation<'_>,
) -> Result<LoadScreenPreludeOutcome, String> {
    let windows = runtime.windows;
    Ok({
        if !matches!(
            kind,
            LoadScreenKind::SinglePlayer | LoadScreenKind::Challenge
        ) {
            return Ok(LoadScreenPreludeOutcome::NotRequired);
        }

        let max_pumps = max_pumps.max(1);
        for pump_index in 0..max_pumps {
            clear_load_screen_cursor_tooltip(runtime);
            let mut step = windows.with_manager(|wm| match kind {
                LoadScreenKind::SinglePlayer => {
                    advance_single_player_load_screen_prelude(wm, runtime)
                }
                LoadScreenKind::Challenge => advance_challenge_load_screen_prelude(wm, runtime),
                _ => LoadScreenPreludeStep::Finished(LoadScreenPreludeOutcome::NotRequired),
            });

            // C++ treats an inactive game window as an immediate movie-loop exit.
            // The Rust host owns focus outside GameClient, so its bounded guard is
            // the equivalent safe terminal path when a decoder never completes.
            if matches!(step, LoadScreenPreludeStep::Pending(_)) && pump_index + 1 == max_pumps {
                step = windows.with_manager(|wm| match kind {
                    LoadScreenKind::SinglePlayer => LoadScreenPreludeStep::Finished(
                        skip_single_player_load_screen_prelude(wm, runtime),
                    ),
                    LoadScreenKind::Challenge => {
                        LoadScreenPreludeStep::Finished(skip_challenge_load_screen_prelude(runtime))
                    }
                    _ => LoadScreenPreludeStep::Finished(LoadScreenPreludeOutcome::NotRequired),
                });
            }

            // This is the exact safe subset of C++ LoadScreen::update ordering:
            // window update → registered display update/draw → setFPMode.
            finish_load_screen_update(presentation_pump.as_deref_mut(), runtime)?;
            if kind == LoadScreenKind::Challenge {
                // C++ ChallengeLoadScreen additionally advances audio after its
                // display draw during the blocking prelude.
                pump_challenge_load_screen_audio(runtime);
            }

            match step {
                LoadScreenPreludeStep::Finished(outcome) => return Ok(outcome),
                LoadScreenPreludeStep::Pending(interval) if !interval.is_zero() => {
                    std::thread::sleep(interval);
                }
                LoadScreenPreludeStep::Pending(_) => {}
            }
        }

        // `max(1)` plus the forced-skip branch above makes this unreachable, but
        // retain a fail-closed terminal result if the loop is ever refactored.
        LoadScreenPreludeOutcome::Skipped
    })
}

fn run_load_screen_prelude_with_limit(
    kind: LoadScreenKind,
    max_pumps: usize,
    runtime: &mut LoadScreenOperation<'_>,
) -> LoadScreenPreludeOutcome {
    run_load_screen_prelude_with_pump(kind, max_pumps, None, runtime)
        .expect("no presentation recipient in non-pump adapter")
}

pub fn load_screen_init_context_from_lobby(
    lobby: &crate::gui::skirmish_setup::SkirmishLobby,
    generals: &ChallengeGenerals,
) -> LoadScreenInitContext {
    use crate::gui::skirmish_setup::PLAYERTEMPLATE_MIN;
    let slots = (0..MAX_LOAD_SCREEN_SLOTS)
        .filter_map(|player_id| {
            let slot = lobby.get_slot(player_id)?;
            slot.is_occupied().then(|| {
                let template_id = slot.get_player_template();
                let store = get_player_template_store();
                let side_name = if template_id == PLAYERTEMPLATE_MIN {
                    GameText::fetch("GUI:Observer")
                } else {
                    usize::try_from(template_id)
                        .ok()
                        .and_then(|index| store.get_nth_player_template(index))
                        .map(|template| multiplayer_template_display_name(template, GameText::fetch))
                        .unwrap_or_else(|| GameText::fetch("GUI:Random"))
                };
                let color = slot.get_color();
                LoadScreenSlotInitContext {
                    player_id: player_id as i32,
                    player_name: slot.get_name().to_string(),
                    side_name,
                    team_number: slot.get_team_number(),
                    apparent_color: (color >= 0).then_some(color),
                    apparent_text_color: multiplayer_apparent_text_color(color),
                    is_ai: slot.is_ai(),
                    has_map: slot.has_map(),
                    visible: true,
                }
            })
        })
        .collect();
    let start_positions = (0..MAX_LOAD_SCREEN_SLOTS)
        .map(|index| {
            let slot = lobby.get_slot(index)?;
            let start = slot.get_start_pos();
            (start >= 0 && slot.get_player_template() > PLAYERTEMPLATE_MIN)
                .then_some(start as usize)
        })
        .collect();
    let local_player_id = lobby.get_local_slot_num();
    let local_slot_has_map = usize::try_from(local_player_id)
        .ok()
        .and_then(|index| lobby.get_slot(index))
        .is_some_and(|slot| slot.has_map());
    let map_name = (!lobby.get_map().is_empty()
        && (lobby.is_game_in_progress() || local_slot_has_map))
        .then(|| lobby.get_map().to_string());
    load_screen_context_from_slots(
        slots,
        start_positions,
        local_player_id,
        map_name,
        generals,
        |index| lobby.get_slot(index).map(|slot| slot.get_player_template()),
    )
}

fn load_screen_context_from_slots(
    slots: Vec<LoadScreenSlotInitContext>,
    start_positions: Vec<Option<usize>>,
    local_player_id: i32,
    map_name: Option<String>,
    generals: &ChallengeGenerals,
    local_player_template: impl FnOnce(usize) -> Option<i32>,
) -> LoadScreenInitContext {
    let local_slot = if local_player_id >= 0 {
        slots.iter().find(|slot| slot.player_id == local_player_id)
    } else {
        slots.first()
    };

    let Some(local_slot) = local_slot else {
        return LoadScreenInitContext::default();
    };
    let local_template = if local_slot.player_id >= 0 {
        let template_index = local_player_template(local_slot.player_id as usize)
            .and_then(|index| usize::try_from(index).ok());
        let store = get_player_template_store();
        template_index
            .and_then(|index| store.get_nth_player_template(index).cloned())
            .or_else(|| store.find_template("FactionObserver").cloned())
    } else {
        None
    };
    let mut context = LoadScreenInitContext {
        local_player_name: local_slot.player_name.clone(),
        local_side_name: local_slot.side_name.clone(),
        local_team_number: local_slot.player_id,
        map_name,
        start_positions,
        slots,
        ..LoadScreenInitContext::default()
    };
    set_multiplayer_load_screen_general(&mut context, local_template.as_ref(), generals, GameText::fetch);
    context
}

/// The Rust template retains the authored label that C++ translates on parse.
pub fn multiplayer_template_display_name(
    template: &PlayerTemplate,
    mut text: impl FnMut(&str) -> String,
) -> String {
    let display_name = template.get_display_name();
    if display_name.contains(':') {
        text(display_name)
    } else {
        display_name.to_string()
    }
}

/// Populate the local portrait, feature text and faction cue from the
/// receiving PlayerTemplate chosen by the lobby or accepted save.
pub fn set_multiplayer_load_screen_general(
    context: &mut LoadScreenInitContext,
    template: Option<&PlayerTemplate>,
    generals: &ChallengeGenerals,
    text: impl FnMut(&str) -> String,
) {
    let presentation =
        multiplayer_local_general_presentation(template, &context.local_side_name, generals, text);
    context.local_template_name = presentation.template_name;
    context.local_general_name = presentation.name;
    context.local_general_features = presentation.features;
    context.local_general_portrait = presentation.portrait;
    context.local_load_screen_music = presentation.load_screen_music;
}

pub fn reset_load_screen(kind: LoadScreenKind, runtime: &mut LoadScreenOperation<'_>) {
    let windows = runtime.windows;
    let descriptor = descriptor_for_kind(kind);
    windows.with_manager(|wm| {
        if let Some(root) = wm.find_window_by_name(descriptor.root) {
            if kind == LoadScreenKind::Multiplayer {
                // LoadScreen.cpp:1282–1298 queues the fade before base layout teardown.
                runtime.effects.stop_the_music_fade();
            }
            let _ = wm.destroy_window(root);
            wm.flush_destroy_queue(&mut runtime.effects);
        }
    });
    runtime.complete_callbacks();
    if kind == LoadScreenKind::Challenge {
        reset_challenge_load_screen_audio_state(runtime);
    } else if kind == LoadScreenKind::SinglePlayer {
        reset_single_player_load_screen_audio_state(runtime);
    } else if kind == LoadScreenKind::MapTransfer {
        reset_map_transfer_load_screen_state(runtime);
    } else if descriptor.slot_count > 0 {
        reset_multiplayer_load_screen_state(runtime);
    }
}

pub fn update_load_screen(
    kind: LoadScreenKind,
    raw_percent: f32,
    runtime: &mut LoadScreenOperation<'_>,
) {
    update_load_screen_with_pump(kind, raw_percent, None, runtime)
        .expect("no presentation recipient in non-pump adapter");
}

pub fn update_load_screen_with_pump(
    kind: LoadScreenKind,
    raw_percent: f32,
    mut presentation_pump: Option<&mut LoadScreenPresentationPump<'_>>,
    runtime: &mut LoadScreenOperation<'_>,
) -> Result<(), String> {
    let windows = runtime.windows;
    let descriptor = descriptor_for_kind(kind);
    let percent = transformed_progress_percent(descriptor, raw_percent);
    if kind == LoadScreenKind::MapTransfer {
        map_transfer_liteupdate(runtime.state, runtime.effects.cursor_mouse_mut());
    }
    clear_load_screen_cursor_tooltip(runtime);
    if kind == LoadScreenKind::MapTransfer {
        finish_load_screen_update(presentation_pump.as_deref_mut(), runtime)?;
        return Ok(());
    }
    if descriptor.slot_count > 0 {
        let local_player_id =
            with_multiplayer_load_screen_state(|state| state.local_player_id, runtime);
        if raw_percent <= 100.0 {
            report_multiplayer_load_progress(runtime.state, local_player_id, percent);
            let _ = process_load_screen_progress(kind, local_player_id, percent, runtime);
        }
        finish_load_screen_update(presentation_pump.as_deref_mut(), runtime)?;
        return Ok(());
    }
    windows.with_manager(|wm| {
        #[cfg(target_arch = "wasm32")]
        if kind == LoadScreenKind::ShellGame {
            hide_window(wm, descriptor.primary_progress, false);
        }
        set_progress_window(
            wm,
            descriptor.primary_progress,
            percent,
            &mut runtime.effects,
        );
        if kind == LoadScreenKind::SinglePlayer {
            set_window_text(
                wm,
                "SinglePlayerLoadScreen.wnd:Percent",
                &format!("{}%", percent as i32),
            );
            let _ = advance_single_player_load_screen_prelude(wm, runtime);
        } else if kind == LoadScreenKind::Challenge {
            let _ = advance_challenge_load_screen_prelude(wm, runtime);
            if raw_percent >= 100.0 {
                finish_challenge_load_screen_audio_postlude(runtime);
            }
        }
    });
    finish_load_screen_update(presentation_pump.as_deref_mut(), runtime)?;

    Ok(())
}

fn clear_load_screen_cursor_tooltip(runtime: &mut LoadScreenOperation<'_>) {
    if let Some(mouse) = runtime.effects.cursor_mouse_mut() {
        mouse.set_cursor_tooltip(String::new(), None, None, None);
    }
}

fn finish_load_screen_update(
    mut presentation_pump: Option<&mut LoadScreenPresentationPump<'_>>,
    runtime: &mut LoadScreenOperation<'_>,
) -> Result<(), String> {
    let windows = runtime.windows;
    windows.with_manager(|wm| wm.update(&mut runtime.effects));
    runtime.complete_callbacks();
    #[cfg(test)]
    if let Some(hook) = load_screen_finish_update_hook() {
        hook(runtime.effects.cursor_mouse_mut());
    }
    let result = pump_load_screen_presentation(presentation_pump.as_deref_mut(), runtime);
    gamelogic::system::game_logic::set_fp_mode();
    result
}

fn pump_load_screen_presentation(
    mut presentation_pump: Option<&mut LoadScreenPresentationPump<'_>>,
    runtime: &mut LoadScreenOperation<'_>,
) -> Result<(), String> {
    if let Some(pump) = presentation_pump {
        pump.pump(runtime)?;
    } else {
        #[cfg(test)]
        pump_load_screen_presentation_test_hook();
    }
    Ok(())
}

#[cfg(test)]
pub fn register_load_screen_presentation_pump(
    hook: impl Fn() + 'static,
) -> Option<LoadScreenPresentationPumpTestHook> {
    LOAD_SCREEN_PRESENTATION_PUMP_TEST_HOOK.with(|state| state.borrow_mut().replace(Rc::new(hook)))
}

#[cfg(test)]
pub fn clear_load_screen_presentation_pump() -> Option<LoadScreenPresentationPumpTestHook> {
    LOAD_SCREEN_PRESENTATION_PUMP_TEST_HOOK.with(|state| state.borrow_mut().take())
}

#[cfg(test)]
fn pump_load_screen_presentation_test_hook() {
    let hook = LOAD_SCREEN_PRESENTATION_PUMP_TEST_HOOK.with(|state| state.borrow().clone());
    if let Some(hook) = hook {
        hook();
    }
}

pub fn register_map_transfer_liteupdate_hook(
    runtime: &mut LoadScreenRuntime,
    hook: impl Fn(Option<&mut crate::input::Mouse>) + Send + Sync + 'static,
) -> Option<MapTransferLiteupdateHook> {
    let hook = Arc::new(hook);
    runtime.map_transfer_liteupdate_hook.replace(hook)
}

pub fn clear_map_transfer_liteupdate_hook(
    runtime: &mut LoadScreenRuntime,
) -> Option<MapTransferLiteupdateHook> {
    runtime.map_transfer_liteupdate_hook.take()
}

pub fn register_multiplayer_load_progress_hook(
    runtime: &mut LoadScreenRuntime,
    hook: impl Fn(i32, i32) + Send + Sync + 'static,
) -> Option<MultiplayerLoadProgressHook> {
    let hook = Arc::new(hook);
    runtime.multiplayer_load_progress_hook.replace(hook)
}

pub fn clear_multiplayer_load_progress_hook(
    runtime: &mut LoadScreenRuntime,
) -> Option<MultiplayerLoadProgressHook> {
    runtime.multiplayer_load_progress_hook.take()
}

#[cfg(test)]
fn register_load_screen_finish_update_hook(
    hook: impl Fn(Option<&mut crate::input::Mouse>) + Send + Sync + 'static,
) -> Option<LoadScreenFinishUpdateHook> {
    LOAD_SCREEN_FINISH_UPDATE_HOOK.with_borrow_mut(|slot| slot.replace(Arc::new(hook)))
}

#[cfg(test)]
fn clear_load_screen_finish_update_hook() -> Option<LoadScreenFinishUpdateHook> {
    LOAD_SCREEN_FINISH_UPDATE_HOOK.with_borrow_mut(|slot| slot.take())
}

#[cfg(test)]
fn load_screen_finish_update_hook() -> Option<LoadScreenFinishUpdateHook> {
    LOAD_SCREEN_FINISH_UPDATE_HOOK.with_borrow(Clone::clone)
}

fn map_transfer_liteupdate(
    runtime: &LoadScreenRuntime,
    mouse: Option<&mut crate::input::Mouse>,
) {
    if let Some(hook) = runtime.map_transfer_liteupdate_hook.as_ref() {
        hook(mouse);
    }
}

fn report_multiplayer_load_progress(
    runtime: &LoadScreenRuntime,
    player_id: i32,
    percentage: f32,
) {
    if !(0.0..=100.0).contains(&percentage) {
        return;
    }
    if let Some(hook) = runtime.multiplayer_load_progress_hook.as_ref() {
        hook(player_id, percentage as i32);
    }
}

pub fn process_load_screen_progress(
    kind: LoadScreenKind,
    player_id: i32,
    percentage: f32,
    runtime: &mut LoadScreenOperation<'_>,
) -> bool {
    let windows = runtime.windows;
    if kind == LoadScreenKind::MapTransfer {
        return false;
    }

    let descriptor = descriptor_for_kind(kind);
    if descriptor.slot_count == 0 || !(0.0..=100.0).contains(&percentage) {
        return false;
    }

    let compact_slot = with_multiplayer_load_screen_state(
        |state| {
            if player_id < 0 || player_id as usize >= MAX_LOAD_SCREEN_SLOTS {
                None
            } else {
                let compact_slot = state.player_lookup[player_id as usize];
                (compact_slot >= 0).then_some(compact_slot as usize)
            }
        },
        runtime,
    );
    let Some(compact_slot) = compact_slot else {
        return false;
    };

    windows.with_manager(|wm| {
        set_progress_window(
            wm,
            &format!("{}{}", descriptor.progress_prefix, compact_slot),
            percentage,
            &mut runtime.effects,
        );
    });
    true
}

#[derive(Default)]
pub struct MissionDeployment {
    pub background: Option<String>,
    pub lines: Vec<String>,
    pub commanders: [MissionCommander; 2],
}

#[derive(Default)]
pub struct MissionCommander {
    pub portrait: Option<String>,
    pub name: String,
    pub rank: String,
    pub strategy: String,
}

/// Reuse the campaign timeline and audio cues without loading a WND layout.
/// The legacy control writes are optional. Movies target owned decoder layers.
pub fn begin_windowless_mission_load(
    kind: LoadScreenKind,
    context: &LoadScreenInitContext,
    runtime: &mut LoadScreenOperation<'_>,
) -> MissionDeployment {
    assert!(matches!(kind, LoadScreenKind::SinglePlayer | LoadScreenKind::Challenge));
    runtime.videos().begin_host_loading();
    let windows = runtime.windows;
    windows.with_manager(|wm| initialize_kind_windows(wm, kind, context, runtime));
    runtime.complete_callbacks();
    let mut deployment = MissionDeployment::default();
    if kind == LoadScreenKind::SinglePlayer {
        deployment.background = runtime.campaign().get_current_campaign()
            .and_then(|campaign| single_player_campaign_images(&campaign.name))
            .map(|(image, _)| image.to_owned());
        let text = &runtime.state.single_player.mission_text;
        deployment.lines = std::iter::once(&text.location)
            .chain(&text.objective_lines)
            .chain(&text.unit_descriptions)
            .filter(|line| !line.trim().is_empty())
            .cloned()
            .collect();
    } else {
        let state = &runtime.state.challenge;
        for (target, source) in deployment.commanders.iter_mut().zip([&state.player, &state.opponent]) {
            if let Some(persona) = source {
                target.portrait = persona.portrait_large.clone();
                target.name = persona.name.clone();
                target.rank = persona.rank.clone();
                target.strategy = persona.strategy.clone();
            }
        }
    }
    deployment
}

pub fn end_windowless_mission_load(kind: LoadScreenKind, runtime: &mut LoadScreenOperation<'_>) {
    match kind {
        LoadScreenKind::Challenge => reset_challenge_load_screen_audio_state(runtime),
        LoadScreenKind::SinglePlayer => reset_single_player_load_screen_audio_state(runtime),
        _ => return,
    }
    runtime.videos().reset();
}

pub struct MissionMovieFrame {
    pub layers: [Option<(u32, u32, Vec<u8>)>; 4],
    pub labels: [[String; 4]; 2],
}

/// Snapshot only after a decoder step. A stalled decoder must leave the prior
/// GPUI frame intact, and the static briefing replaces the finished movie.
pub fn mission_movie_frame(
    kind: LoadScreenKind,
    runtime: &mut LoadScreenOperation<'_>,
) -> Option<MissionMovieFrame> {
    use super::window_video_manager::LoadMovieLayer::*;
    let movie_active = match kind {
        LoadScreenKind::Challenge => runtime.state.challenge.high_spec_prelude_active,
        LoadScreenKind::SinglePlayer => runtime.state.single_player.movie_prelude_active,
        _ => false,
    };
    if !movie_active {
        return None;
    }
    let videos = runtime.videos();
    let background = videos.load_frame(Background)?;
    let layers = [Some(background), videos.load_frame(Left), videos.load_frame(Right), videos.load_frame(Versus)];
    let mut labels = <[[String; 4]; 2]>::default();
    if kind == LoadScreenKind::Challenge {
        let state = &runtime.state.challenge;
        let count = ((state.current_frame - FRAME_TELETYPE_START).max(0) / TELETYPE_UPDATE_FREQ) as usize;
        for (lines, source) in labels.iter_mut().zip([&state.player, &state.opponent]) {
            if let Some(persona) = source {
                *lines = [&persona.big_name, &persona.name, &persona.rank, &persona.strategy]
                    .map(|s| s.chars().take(count).collect());
            }
        }
    }
    Some(MissionMovieFrame { layers, labels })
}
