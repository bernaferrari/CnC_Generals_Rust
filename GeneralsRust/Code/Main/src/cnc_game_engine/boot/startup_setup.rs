//! Startup masks, audio channel flags, legacy archive cleanup, control bar hide, and model GPU buffer creation.
#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;

impl CnCGameEngine {
    pub(in super::super) fn initialize_cpp_startup_masks() {
        game_engine::common::system::kind_of::init_kind_of_masks();
        Self::init_disabled_masks();
    }

    pub(in super::super) fn init_disabled_masks() {
        game_engine::common::system::disabled_types::init_disabled_masks();
    }

    pub(in super::super) fn startup_audio_should_quit(
        disabled: bool,
        prewarmed: bool,
        retry_output: impl FnOnce() -> bool,
    ) -> bool {
        !disabled && !prewarmed && !retry_output()
    }

    pub(in super::super) fn apply_startup_audio_channel_flags(
        subsystem_manager: &mut crate::subsystem_manager::SubsystemManager,
    ) {
        let global = game_engine::common::global_data::read();
        let audio_on = global.writable.audio_on;
        let music_on = global.writable.music_on;
        let sounds_on = global.writable.sounds_on;
        let speech_on = global.writable.speech_on;
        let sounds_3d_on = global.audio.sounds_3d_on;
        drop(global);

        if let Some(manager) = game_engine::common::audio::game_audio::get_global_audio_manager() {
            if let Ok(mut audio) = manager.lock() {
                // C++ GameEngine.cpp:537-540 TheAudio->setOn per affect.
                audio.set_on(
                    audio_on && music_on,
                    generals_game_domain::audio::AudioAffect::Music,
                );
                audio.set_on(
                    audio_on && sounds_on,
                    generals_game_domain::audio::AudioAffect::Sound,
                );
                audio.set_on(
                    audio_on && sounds_3d_on,
                    generals_game_domain::audio::AudioAffect::Sound3D,
                );
                audio.set_on(
                    audio_on && speech_on,
                    generals_game_domain::audio::AudioAffect::Speech,
                );
            }
        }

        if let Some(audio) = subsystem_manager.get_mut::<AudioManagerSubsystem>() {
            audio.apply_startup_channel_flags(
                audio_on,
                music_on,
                sounds_on,
                sounds_3d_on,
                speech_on,
            );
        }
    }

    pub(in super::super) fn remove_legacy_duplicate_inizh_big_best_effort() {
        let legacy_path = std::path::Path::new("Data").join("INI").join("INIZH.big");
        if !legacy_path.exists() {
            return;
        }

        match std::fs::remove_file(&legacy_path) {
            Ok(()) => info!(
                "Removed legacy duplicate INI archive to match C++ startup cleanup: {}",
                legacy_path.display()
            ),
            Err(err) => warn!(
                "Failed to remove legacy duplicate INI archive '{}': {}",
                legacy_path.display(),
                err
            ),
        }
    }

    pub(in super::super) fn hide_control_bar(&mut self) {
        // C++ GameEngine::init / HideControlBar — hide the live WND parent.
        #[cfg(feature = "game_client")]
        {
            self.hide_owned_control_bar(true);
        }
        // Soft GameHUD visibility stays paired for construction-ghost.
        if self.game_hud_mut().hud_visible() {
            self.game_hud_mut().toggle_visibility();
        }
    }
}
