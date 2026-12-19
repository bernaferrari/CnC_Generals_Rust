// Subsystem manager lifecycle.
// Split from `core/game_client.rs` dump. Included by `game_client/mod.rs`
// so this stays one logical `game_client` module (public API identical).

#[inline]
fn lock_or_recover<T>(lock: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match lock.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

#[inline]
fn read_or_recover<T>(lock: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    match lock.read() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

#[inline]
fn write_or_recover<T>(lock: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    match lock.write() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// Manages subsystem lifecycle and dependencies
pub struct SubsystemManager {
    display: Option<Arc<Mutex<GraphicsDisplay>>>,
    audio: Option<Arc<Mutex<AudioSubsystem>>>,
    input_keyboard: Option<crate::input::Keyboard>,
    input_mouse: Option<crate::input::Mouse>,
    terrain_visual: Option<Arc<Mutex<TerrainVisualStub>>>,
    window_manager_initialized: bool,
    font_library: Option<Arc<parking_lot::Mutex<FontLibrarySubsystem>>>,
    header_templates: Option<Arc<parking_lot::Mutex<HeaderTemplateManagerSubsystem>>>,
    display_strings: Option<Arc<Mutex<DisplayStringManagerSubsystem>>>,
    in_game_ui: Option<InGameUISubsystem>,
    video_player: Option<Arc<Mutex<VideoPlayerSubsystem>>>,
    decal_manager: Option<Arc<Mutex<DecalManager>>>,
    asset_manager: Option<Arc<AssetManager>>,
    platform_context: Option<PlatformContext>,
}

// Subsystem manager implementation

impl SubsystemManager {
    fn new() -> Self {
        Self {
            display: None,
            audio: None,
            input_keyboard: None,
            input_mouse: None,
            terrain_visual: None,
            window_manager_initialized: false,
            font_library: None,
            header_templates: None,
            display_strings: None,
            in_game_ui: None,
            video_player: None,
            decal_manager: None,
            asset_manager: None,
            platform_context: None,
        }
    }

    fn reset_in_game_ui(&mut self) -> GameClientResult<()> {
        if let Some(ui) = self.in_game_ui.as_mut() {
            ui.reset()?;
        }
        Ok(())
    }

    fn reset_all(
        &mut self,
        fx: &mut crate::display::display_fx::DisplayFxState,
        lighting: &game_engine::common::ini::ini_game_data::LightingContentRules,
    ) -> GameClientResult<()> {
        if let Some(ref display) = self.display {
            lock_or_recover(display).reset_receiving(fx, lighting)?;
        }

        if let Some(ref audio) = self.audio {
            lock_or_recover(audio).reset()?;
        }

        if let Some(ref mut keyboard) = self.input_keyboard {
            keyboard.reset()?;
        }

        if let Some(ref mut mouse) = self.input_mouse {
            mouse.reset()?;
        }

        if let Some(ref terrain) = self.terrain_visual {
            lock_or_recover(terrain).reset()?;
        }
        // C++ GameClient::reset does not reset TheWindowManager (GameClient.cpp:426-457).
        // Destroying root windows here wipes MainMenu.wnd on GAME_SHELL apply (hq-3vo4).

        if let Some(ref font_library) = self.font_library {
            font_library.lock().reset()?;
        }

        if let Some(ref header_templates) = self.header_templates {
            header_templates.lock().reset()?;
        }

        if let Some(ref display_strings) = self.display_strings {
            lock_or_recover(display_strings).reset()?;
        }

        if let Some(ref video) = self.video_player {
            lock_or_recover(video).reset()?;
        }

        if let Some(ref decals) = self.decal_manager {
            if let Ok(mut guard) = decals.lock() {
                guard.clear_all();
            }
        }

        Ok(())
    }
}
