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

    /// Set music volume
    pub fn set_music_volume(&mut self, volume: f32) {
        self.audio_manager.set_music_volume(volume);
    }

    /// Set sound effects volume
    pub fn set_sfx_volume(&mut self, volume: f32) {
        self.audio_manager.set_sfx_volume(volume);
    }

    /// Play faction-specific music
    pub async fn play_faction_music(&mut self, faction: &str) -> Result<()> {
        if !self.initialized {
            return Err(anyhow!("AssetManager not initialized"));
        }
        self.audio_manager
            .play_faction_music(&mut self.archive_system, faction)
            .await
    }
}

pub async fn play_cnc_sound_effect(sound_name: &str) -> Result<()> {
    play_cnc_sound_effect_scaled(sound_name, 1.0).await
}

pub async fn play_cnc_sound_effect_scaled(sound_name: &str, volume_scale: f32) -> Result<()> {
    let manager = get_asset_manager().ok_or_else(|| anyhow!("Asset manager not initialized"))?;
    #[cfg(not(target_arch = "wasm32"))]
    {
        let sound_name = sound_name.to_owned();
        blocking::unblock(move || {
            let mut manager = lock_or_recover(&manager);
            manager.play_sound_effect_scaled_sync(&sound_name, volume_scale)
        })
        .await
    }
    #[cfg(target_arch = "wasm32")]
    lock_or_recover(&manager).play_sound_effect_scaled_sync(sound_name, volume_scale)
}

pub fn toggle_cnc_music() {
    let Some(manager) = get_asset_manager() else {
        return;
    };
    let toggle = move || {
        let Ok(manager) = manager.lock() else {
            log::warn!("Skipping toggle_cnc_music: asset manager lock poisoned");
            return;
        };
        manager.toggle_background_music();
    };
    #[cfg(not(target_arch = "wasm32"))]
    blocking::unblock(toggle).detach();
    #[cfg(target_arch = "wasm32")]
    toggle();
}
