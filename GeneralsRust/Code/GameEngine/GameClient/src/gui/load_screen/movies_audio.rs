// Split from `gui/load_screen.rs` dump. Included by `load_screen/mod.rs`.

fn finished_prelude_outcome(state: LoadScreenPreludeState) -> Option<LoadScreenPreludeOutcome> {
    match state {
        LoadScreenPreludeState::NotRequired => Some(LoadScreenPreludeOutcome::NotRequired),
        LoadScreenPreludeState::Complete => Some(LoadScreenPreludeOutcome::Complete),
        LoadScreenPreludeState::Failed => Some(LoadScreenPreludeOutcome::Failed),
        LoadScreenPreludeState::Skipped => Some(LoadScreenPreludeOutcome::Skipped),
        LoadScreenPreludeState::Movie => None,
    }
}

fn completed_prelude_state(outcome: LoadScreenPreludeOutcome) -> LoadScreenPreludeState {
    match outcome {
        LoadScreenPreludeOutcome::Complete => LoadScreenPreludeState::Complete,
        LoadScreenPreludeOutcome::Skipped => LoadScreenPreludeState::Skipped,
        LoadScreenPreludeOutcome::Failed => LoadScreenPreludeState::Failed,
        LoadScreenPreludeOutcome::NotRequired => LoadScreenPreludeState::NotRequired,
    }
}

fn play_single_player_movie(
    wm: &mut WindowManager,
    window_name: &str,
    movie_name: &str,
    runtime: &mut LoadScreenOperation<'_>,
) -> bool {
    if movie_name.is_empty() {
        return false;
    }
    #[cfg(test)]
    if let Some(hook) = single_player_movie_play_hook() {
        return hook(movie_name);
    }
    if runtime.videos().host_loading() {
        return runtime.videos().play_host_load_movie(
            super::window_video_manager::LoadMovieLayer::Background,
            movie_name,
            WindowVideoPlayType::Once,
        );
    }
    let Some(window) = wm.find_window_by_name(window_name) else {
        return false;
    };
    with_window_video_manager(runtime.videos(), |manager| {
        manager.play_movie(window, movie_name.to_string(), WindowVideoPlayType::Once)
    })
}

fn is_single_player_movie_playing(movie_name: &str, runtime: &mut LoadScreenOperation<'_>) -> bool {
    #[cfg(test)]
    if let Some(hook) = single_player_movie_playing_hook() {
        return hook(movie_name);
    }
    with_window_video_manager(runtime.videos(), |manager| {
        manager.is_movie_playing(movie_name)
    })
}

fn play_challenge_background_movie(
    wm: &mut WindowManager,
    window_name: &str,
    movie_name: &str,
    runtime: &mut LoadScreenOperation<'_>,
) -> bool {
    if movie_name.is_empty() {
        return false;
    }
    #[cfg(test)]
    if let Some(hook) = challenge_movie_play_hook() {
        return hook(movie_name);
    }
    if runtime.videos().host_loading() {
        return runtime.videos().play_host_load_movie(
            super::window_video_manager::LoadMovieLayer::Background,
            movie_name,
            WindowVideoPlayType::Once,
        );
    }
    let Some(window) = wm.find_window_by_name(window_name) else {
        return false;
    };
    with_window_video_manager(runtime.videos(), |manager| {
        manager.play_movie(window, movie_name.to_string(), WindowVideoPlayType::Once)
    })
}

fn play_challenge_movie(
    wm: &mut WindowManager,
    window_name: &str,
    movie_name: &str,
    runtime: &mut LoadScreenOperation<'_>,
) -> bool {
    if movie_name.is_empty() {
        return false;
    }
    if runtime.videos().host_loading() {
        use super::window_video_manager::LoadMovieLayer;
        let layer = match window_name {
            "ChallengeLoadScreen.wnd:PortraitMovieLeft" => LoadMovieLayer::Left,
            "ChallengeLoadScreen.wnd:PortraitMovieRight" => LoadMovieLayer::Right,
            "ChallengeLoadScreen.wnd:OverlayVs" => LoadMovieLayer::Versus,
            _ => return false,
        };
        return runtime.videos().play_host_load_movie(
            layer,
            movie_name,
            WindowVideoPlayType::ShowLastFrame,
        );
    }
    let Some(window) = wm.find_window_by_name(window_name) else {
        return false;
    };
    with_window_video_manager(runtime.videos(), |manager| {
        manager.play_movie(
            window,
            movie_name.to_string(),
            WindowVideoPlayType::ShowLastFrame,
        )
    })
}

/// Advance the Challenge background exactly once and retain its final authored
/// frame when a one-shot entry removes itself from WindowVideoManager. A frame
/// that is not decoder-ready remains pending, matching C++'s short Sleep(1)
/// retry instead of treating it as a rendered animation step.
fn advance_challenge_background_movie(
    movie_name: &str,
    runtime: &mut LoadScreenOperation<'_>,
) -> Option<LoadScreenMovieAdvance> {
    #[cfg(test)]
    if let Some(hook) = challenge_movie_advance_hook() {
        return hook(movie_name);
    }

    with_window_video_manager(runtime.videos(), |manager| {
        let before = manager.movie_progress(movie_name);
        if let Some(before) = before {
            if !before.frame_ready {
                return Some(LoadScreenMovieAdvance {
                    frame_index: before.frame_index,
                    frame_count: before.frame_count,
                    completed: false,
                });
            }
        }
        manager.update();
        if let Some(after) = manager.movie_progress(movie_name) {
            return Some(LoadScreenMovieAdvance {
                frame_index: after.frame_index,
                frame_count: after.frame_count,
                completed: false,
            });
        }

        before.map(|before| LoadScreenMovieAdvance {
            frame_index: before.frame_count.saturating_sub(1).max(before.frame_index),
            frame_count: before.frame_count,
            completed: true,
        })
    })
}

#[cfg(test)]
fn register_single_player_movie_play_hook(
    hook: impl Fn(&str) -> bool + Send + Sync + 'static,
) -> Option<SinglePlayerMoviePlayHook> {
    let hook = Arc::new(hook);
    SINGLE_PLAYER_MOVIE_PLAY_HOOK.with_borrow_mut(|slot| slot.replace(hook))
}

#[cfg(test)]
fn register_single_player_movie_playing_hook(
    hook: impl Fn(&str) -> bool + Send + Sync + 'static,
) -> Option<SinglePlayerMoviePlayHook> {
    let hook = Arc::new(hook);
    SINGLE_PLAYER_MOVIE_PLAYING_HOOK.with_borrow_mut(|slot| slot.replace(hook))
}

#[cfg(test)]
fn clear_single_player_movie_play_hook() -> Option<SinglePlayerMoviePlayHook> {
    SINGLE_PLAYER_MOVIE_PLAY_HOOK.with_borrow_mut(|slot| slot.take())
}

#[cfg(test)]
fn clear_single_player_movie_playing_hook() -> Option<SinglePlayerMoviePlayHook> {
    SINGLE_PLAYER_MOVIE_PLAYING_HOOK.with_borrow_mut(|slot| slot.take())
}

#[cfg(test)]
fn single_player_movie_play_hook() -> Option<SinglePlayerMoviePlayHook> {
    SINGLE_PLAYER_MOVIE_PLAY_HOOK.with_borrow(Clone::clone)
}

#[cfg(test)]
fn single_player_movie_playing_hook() -> Option<SinglePlayerMoviePlayHook> {
    SINGLE_PLAYER_MOVIE_PLAYING_HOOK.with_borrow(Clone::clone)
}

#[cfg(test)]
fn register_challenge_movie_play_hook(
    hook: impl Fn(&str) -> bool + Send + Sync + 'static,
) -> Option<ChallengeMoviePlayHook> {
    CHALLENGE_MOVIE_PLAY_HOOK.with_borrow_mut(|slot| slot.replace(Arc::new(hook)))
}

#[cfg(test)]
fn clear_challenge_movie_play_hook() -> Option<ChallengeMoviePlayHook> {
    CHALLENGE_MOVIE_PLAY_HOOK.with_borrow_mut(|slot| slot.take())
}

#[cfg(test)]
fn challenge_movie_play_hook() -> Option<ChallengeMoviePlayHook> {
    CHALLENGE_MOVIE_PLAY_HOOK.with_borrow(Clone::clone)
}

#[cfg(test)]
fn register_challenge_movie_advance_hook(
    hook: impl Fn(&str) -> Option<LoadScreenMovieAdvance> + Send + Sync + 'static,
) -> Option<ChallengeMovieAdvanceHook> {
    CHALLENGE_MOVIE_ADVANCE_HOOK.with_borrow_mut(|slot| slot.replace(Arc::new(hook)))
}

#[cfg(test)]
fn clear_challenge_movie_advance_hook() -> Option<ChallengeMovieAdvanceHook> {
    CHALLENGE_MOVIE_ADVANCE_HOOK.with_borrow_mut(|slot| slot.take())
}

#[cfg(test)]
fn challenge_movie_advance_hook() -> Option<ChallengeMovieAdvanceHook> {
    CHALLENGE_MOVIE_ADVANCE_HOOK.with_borrow(Clone::clone)
}

fn play_audio_event(event_name: &str, runtime: &mut LoadScreenOperation<'_>) {
    let _ = add_audio_event(event_name, runtime);
}
fn add_audio_event(
    event_name: &str,
    runtime: &mut LoadScreenOperation<'_>,
) -> Option<crate::gui::menu_audio::MenuAudioHandle> {
    if event_name.is_empty() {
        return None;
    }
    runtime.effects.play_menu_audio(event_name)
}
