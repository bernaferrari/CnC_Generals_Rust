// Subsystem manager lifecycle.
// Split from `core/game_client.rs` dump. Included by `game_client/mod.rs`
// so this stays one logical `game_client` module (public API identical).

use game_engine::common::system::critical_section::{
    lock_or_recover, read_or_recover, write_or_recover,
};

/// Manages subsystem lifecycle and dependencies
pub struct SubsystemManager {
    input_mouse: Option<crate::input::Mouse>,
    font_library: Option<Arc<parking_lot::Mutex<FontLibrarySubsystem>>>,
    display_strings: Option<Arc<Mutex<DisplayStringManagerSubsystem>>>,
    in_game_ui: Option<InGameUi>,
    video_player: Option<Arc<Mutex<VideoPlayerSubsystem>>>,
}

// Subsystem manager implementation

impl SubsystemManager {
    fn new() -> Self {
        Self {
            input_mouse: None,
            font_library: None,
            display_strings: None,
            in_game_ui: None,
            video_player: None,
        }
    }

    fn reset_in_game_ui(&mut self) -> GameClientResult<()> {
        if let Some(ui) = self.in_game_ui.as_mut() {
            ui.reset()?;
        }
        Ok(())
    }

    fn reset_all(&mut self) -> GameClientResult<()> {
        if let Some(ref mut mouse) = self.input_mouse {
            mouse.reset()?;
        }

        if let Some(ref font_library) = self.font_library {
            font_library.lock().reset()?;
        }


        if let Some(ref display_strings) = self.display_strings {
            lock_or_recover(display_strings).reset()?;
        }

        if let Some(ref video) = self.video_player {
            lock_or_recover(video).reset()?;
        }

        Ok(())
    }
}
