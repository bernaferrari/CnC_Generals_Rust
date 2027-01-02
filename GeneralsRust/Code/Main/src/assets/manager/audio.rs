////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

//! Audio playback and music controls on `AssetManager`.

use super::AssetManager;
use anyhow::{Result, anyhow};

impl AssetManager {
    /// Bind the TheAudio of the engine that owns these assets.
    pub fn bind_engine_audio(&mut self, audio: std::sync::Arc<game_engine::common::common_services::CommonServices>) {
        self.audio_manager.bind_engine_audio(audio);
    }

    /// Play sound effect from archives
    pub async fn play_sound_effect(&mut self, sound_name: &str) -> Result<()> {
        self.play_sound_effect_scaled(sound_name, 1.0).await
    }

    pub async fn play_sound_effect_scaled(
        &mut self,
        sound_name: &str,
        volume_scale: f32,
    ) -> Result<()> {
        self.play_sound_effect_scaled_sync(sound_name, volume_scale)
    }

    pub(crate) fn play_sound_effect_scaled_sync(
        &mut self,
        sound_name: &str,
        volume_scale: f32,
    ) -> Result<()> {
        if !self.initialized {
            return Err(anyhow!("AssetManager not initialized"));
        }

        self.audio_manager
            .play_sound_effect_scaled_sync(&mut self.archive_system, sound_name, volume_scale)
    }
}
