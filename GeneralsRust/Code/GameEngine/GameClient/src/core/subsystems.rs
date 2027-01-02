//! Lightweight subsystem helpers used by the GameClient.  These implementations
//! provide enough behaviour for non-platform builds while keeping dependencies
//! minimal.

#[cfg(test)]
mod font_library_tests;

use crate::{
    system::SubsystemInterface,
    video_player::{VideoPlayerHandle, VideoPlayerInterface as _},
};

use crate::core::game_client::VideoPlayerInterface;

/// Thin wrapper around the existing font library module.
#[derive(Default)]
pub struct FontLibrarySubsystem {
    inner: crate::gui::font::FontLibrary,
}

impl FontLibrarySubsystem {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SubsystemInterface for FontLibrarySubsystem {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.inner.init_mut()?;
        Ok(())
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.inner.reset_mut()?;
        Ok(())
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.inner.update_mut()?;
        Ok(())
    }
}

/// Video player subsystem state.
pub struct VideoPlayerSubsystem {
    slot: VideoPlayerHandle,
    search_paths: crate::video_player::VideoSearchPaths,
}

impl VideoPlayerSubsystem {
    pub fn new(slot: VideoPlayerHandle, search_paths: crate::video_player::VideoSearchPaths) -> Self {
        Self { slot, search_paths }
    }
}

impl SubsystemInterface for VideoPlayerSubsystem {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let initialized = self.slot.lock().map(|guard| guard.is_some()).unwrap_or(false);
        if initialized {
            if let Ok(mut guard) = self.slot.lock() {
                if let Some(player) = guard.as_mut() {
                    player.set_search_paths(self.search_paths.clone());
                }
            }
        } else {
            let catalogs = crate::video_player::VideoIniCatalogSources::from_game_file_system();
            crate::video_player::init_video_player_slot(&self.slot, &self.search_paths, &catalogs);
        }
        Ok(())
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if let Ok(mut guard) = self.slot.lock() {
            if let Some(player) = guard.as_mut() { player.reset(); }
        }
        Ok(())
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if let Ok(mut guard) = self.slot.lock() {
            if let Some(player) = guard.as_mut() { player.update(); }
        }
        Ok(())
    }
}

impl VideoPlayerInterface for VideoPlayerSubsystem {}

pub fn create_mouse() -> crate::input::Mouse {
    // OS delivery and client updates borrow this receiving client's virtual device.
    crate::input::Mouse::new()
}
