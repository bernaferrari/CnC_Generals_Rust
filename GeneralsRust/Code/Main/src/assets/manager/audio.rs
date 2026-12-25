////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

//! Audio playback and music controls on `AssetManager`.

use super::{AssetManager, get_asset_manager};
use crate::lock_or_recover;
use anyhow::{Result, anyhow};
use log::info;

impl AssetManager {
    /// Start shell/menu music through TheAudio authored event (C++ Music.ini Shell).
    pub async fn start_background_music(&mut self) -> Result<()> {
        if !self.initialized {
            return Err(anyhow!("AssetManager not initialized"));
        }

        info!("Starting C&C background music via TheAudio");
        self.audio_manager
            .play_random_cnc_music(&mut self.archive_system)
            .await
    }

    /// Bind the TheAudio of the engine that owns these assets.
    pub fn bind_engine_audio(&mut self, audio: gamelogic::helpers::TheAudio) {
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

    /// Toggle background music
    pub fn toggle_background_music(&self) {
        self.audio_manager.toggle_background_music();
    }

}

