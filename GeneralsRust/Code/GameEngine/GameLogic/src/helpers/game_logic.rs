// TheGameLogic singleton bridge
//
// Split from `helpers.rs` for module-size parity.
// Observable behavior is unchanged.

/// TheGameLogic singleton bridge - global game state access (matching C++ TheGameLogic)
pub struct TheGameLogic;

fn session() -> std::sync::Arc<crate::system::engine_stores::WorldServices> {
    crate::system::engine_stores::active_services()
}

pub(crate) fn store_global_difficulty(difficulty: i32) {
    session().session_flags().global_difficulty.store(difficulty, Ordering::Relaxed);
}

impl TheGameLogic {
    /// Get current frame number (mirrors C++ TheGameLogic::Get_Frame)
    pub fn get_frame() -> UnsignedInt {
        crate::system::engine_stores::try_active_services().map_or(0, |world| world.logic_frame())
    }

    /// Set the paused state of the game (matches C++ TheGameLogic::setGamePaused).
    pub fn set_game_paused(paused: Bool, pause_music: Bool) {
        let world = session();
        let current = world.session_flags().game_paused.load(Ordering::Relaxed);
        if current == paused {
            return;
        }

        world.session_flags().game_paused.store(paused, Ordering::Relaxed);
        world.session_flags().game_pause_music.store(paused && pause_music, Ordering::Relaxed);

        if let Some(hooks) = game_pause_hooks() {
            hooks.on_game_pause_state_changed(paused);
        }

        // C++ GameLogic::setGamePaused pauses this engine's TheAudio.
        {
            let audio = TheAudio::of(&world);
            if paused {
                if pause_music {
                    audio.pause_audio(EngineAudioAffect::All);
                } else {
                    audio.pause_audio(EngineAudioAffect::Sound);
                    audio.pause_audio(EngineAudioAffect::Sound3D);
                    audio.pause_audio(EngineAudioAffect::Speech);
                }
            } else if pause_music {
                audio.resume_audio(EngineAudioAffect::All);
            } else {
                audio.resume_audio(EngineAudioAffect::Sound);
                audio.resume_audio(EngineAudioAffect::Sound3D);
                audio.resume_audio(EngineAudioAffect::Speech);
            }
        }
    }

    /// Return the paused state of the game.
    pub fn is_game_paused() -> Bool {
        session().session_flags().game_paused.load(Ordering::Relaxed)
    }
}
