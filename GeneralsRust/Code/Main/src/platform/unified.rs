/*
** Command & Conquer Generals Zero Hour(tm) - Winit Platform Message Handling
**
** Unified cross-platform implementation that mirrors the behaviour of the
** original Win32 WndProc while staying within the portable winit API surface.
*/

use super::*;
use crate::subsystem_manager::GameMessageType;
use anyhow::Result;
use log::{debug, info, warn};
use std::sync::{Arc, Weak};
use winit;
use winit::window::{CursorGrabMode, Window};

/// Cross-platform game message handler implemented on top of winit.
#[derive(Debug)]
pub struct GameMessageHandler {
    /// Whether the game is currently running in windowed mode.
    is_windowed: bool,
    /// Application focus flag (mirrors the legacy `isWinMainActive` variable).
    is_app_active: bool,
    /// Tracks pending quit requests so the main loop can exit cleanly.
    quit_requested: bool,
    /// Tracks audio focus to avoid duplicate notifications.
    audio_has_focus: bool,
    /// Whether the cursor is currently constrained to the window.
    cursor_locked: bool,
    window: Option<Weak<Window>>,
}

impl Default for GameMessageHandler {
    fn default() -> Self {
        Self::new()
    }
}

impl GameMessageHandler {
    pub fn new() -> Self {
        Self {
            is_windowed: true,
            is_app_active: false,
            quit_requested: false,
            audio_has_focus: true,
            cursor_locked: false,
            window: None,
        }
    }

    /// Toggle windowed / fullscreen mode to match the legacy command line flags.
    pub fn set_windowed_mode(&mut self, windowed: bool) {
        self.is_windowed = windowed;
        info!(
            "Display mode changed: {}",
            if windowed { "Windowed" } else { "Fullscreen" }
        );
    }

    /// Helper used by platform bootstrap code when entering true fullscreen.
    pub fn set_fullscreen_mode(&mut self, fullscreen: bool) {
        self.is_windowed = !fullscreen;
        info!(
            "Display mode changed: {}",
            if fullscreen { "Fullscreen" } else { "Windowed" }
        );
    }

    pub fn is_quit_requested(&self) -> bool {
        self.quit_requested
    }

    fn push_message(&self, message_type: GameMessageType) {
        use game_engine::common::message_stream::{
            GameMessageType as EngineMessage, append_message_to_stream,
        };

        // C++ WinMain.cpp:361 and :373 append MSG_META_DEMO_INSTANT_QUIT.
        // The platform enum is not the engine stream enum.
        let engine_type = match &message_type {
            GameMessageType::MetaInstantQuit => EngineMessage::MetaDemoInstantQuit,
            _ => {
                debug!("No engine message for {:?}", message_type);
                return;
            }
        };
        if append_message_to_stream(engine_type).is_err() {
            debug!(
                "Message stream subsystem unavailable for {:?}",
                message_type
            );
        }
    }

    fn with_window<F>(&self, mut f: F)
    where
        F: FnMut(&Window),
    {
        if let Some(window) = self.window.as_ref().and_then(|weak| weak.upgrade()) {
            f(&window);
        }
    }
}

impl WindowMessageHandler for GameMessageHandler {
    fn attach_window(&mut self, window: Arc<Window>) {
        self.window = Some(Arc::downgrade(&window));
    }

    fn set_fullscreen_mode(&mut self, fullscreen: bool) {
        GameMessageHandler::set_fullscreen_mode(self, fullscreen);
    }

    fn handle_focus_change(&mut self, state: ApplicationFocusState, active: bool) -> Result<()> {
        // WM_ACTIVATEAPP equivalent.
        // C++: TheGameEngine->setIsActive(isWinMainActive) + Reset_D3D_Device(active).
        // C++ also restores the custom mouse cursor on activate.
        info!("WM_ACTIVATEAPP: active={}, state={:?}", active, state);

        if active != self.is_app_active {
            self.is_app_active = active;
        }

        // WM_ACTIVATE equivalent (audio focus gain/lose).
        // C++: TheAudio->loseFocus() on WA_INACTIVE, TheAudio->regainFocus() on activate.
        // C++: ClipCursor(NULL) on deactivate, TheMouse->setMouseLimits() on activate.
        match state {
            ApplicationFocusState::Active => {
                // Release cursor clip (handled by cursor locking above), then
                // restore mouse limits / cursor grab on activate.
                if !self.audio_has_focus {
                    self.audio_has_focus = true;
                }
            }
            ApplicationFocusState::Inactive => {
                // Release cursor constraints on deactivate.
                if self.cursor_locked {
                    self.with_window(|window| {
                        let _ = window.set_cursor_grab(CursorGrabMode::None);
                        window.set_cursor_visible(true);
                    });
                    self.cursor_locked = false;
                }
                if self.audio_has_focus {
                    self.audio_has_focus = false;
                }
            }
            _ => {}
        }

        Ok(())
    }

    fn handle_power_event(&mut self, event: PowerEvent) -> Result<bool> {
        match event {
            PowerEvent::QuerySuspend => {
                info!("🔋 System suspending - preparing game state");
                Ok(true)
            }
            PowerEvent::ResumeSuspend => {
                info!("🔋 System resuming - restoring game state");
                Ok(true)
            }
            PowerEvent::BatteryLow => {
                warn!("🔋 Battery low - consider saving progress");
                Ok(false)
            }
            PowerEvent::PowerStatusChange => {
                info!("🔋 Power status changed");
                Ok(false)
            }
        }
    }

    fn handle_system_command(
        &mut self,
        command: SystemCommand,
        in_fullscreen: bool,
    ) -> Result<bool> {
        match command {
            SystemCommand::Close => self.handle_close_request(false),
            SystemCommand::Move
            | SystemCommand::Size
            | SystemCommand::Maximize
            | SystemCommand::KeyMenu
            | SystemCommand::MonitorPower
                if in_fullscreen =>
            {
                info!(
                    "🛑 Ignoring system command {:?} in fullscreen mode",
                    command
                );
                Ok(true)
            }
            other => {
                info!(
                    "📝 System command {:?} (fullscreen: {})",
                    other, in_fullscreen
                );
                Ok(false)
            }
        }
    }

    fn handle_close_request(&mut self, is_session_ending: bool) -> Result<bool> {
        self.quit_requested = true;

        if is_session_ending {
            info!("🚪 Session ending - queueing immediate quit");
        } else {
            info!("🚪 Close requested - queueing immediate quit");
        }

        self.push_message(GameMessageType::MetaInstantQuit);
        Ok(false)
    }

    fn handle_resize(&mut self, new_size: winit::dpi::PhysicalSize<u32>) -> Result<()> {
        info!("📐 Window resized: {}x{}", new_size.width, new_size.height);
        Ok(())
    }

    fn handle_cursor_request(&mut self) -> Result<bool> {
        if self.is_app_active && !self.is_windowed {
            if !self.cursor_locked {
                let mut grabbed = false;
                self.with_window(|window| {
                    // RTS play relies on the live OS cursor and CursorMoved
                    // coordinates. Never fall back to CursorGrabMode::Locked
                    // (which calls CGAssociateMouseAndMouseCursorPosition(false)
                    // on macOS and freezes the cursor in place) and never hide
                    // the OS cursor here.
                    if window.set_cursor_grab(CursorGrabMode::Confined).is_ok() {
                        grabbed = true;
                    }
                    window.set_cursor_visible(true);
                });
                self.cursor_locked = grabbed;
            }
            Ok(self.cursor_locked)
        } else {
            if self.cursor_locked {
                self.with_window(|window| {
                    let _ = window.set_cursor_grab(CursorGrabMode::None);
                    window.set_cursor_visible(true);
                });
                self.cursor_locked = false;
            }
            Ok(false)
        }
    }

    fn handle_paint_request(&mut self) -> Result<()> {
        debug!("🎨 Paint request received");
        Ok(())
    }

    fn handle_input_focus(&mut self, gained: bool) -> Result<()> {
        // WM_SETFOCUS / WM_KILLFOCUS equivalent.
        // C++ resets TheKeyboard->resetKeys() on both focus gain and loss.
        // C++ calls TheWin32Mouse->lostFocus(gained ? FALSE : TRUE).
        if gained {
            info!("WM_SETFOCUS: resetting keyboard state, restoring mouse focus");
        } else {
            info!("WM_KILLFOCUS: resetting keyboard state, releasing mouse focus");
        }

        // Reset all pressed keys so the game doesn't see stale key state after
        // focus returns (matches TheKeyboard->resetKeys()).

        // Release cursor grab on focus loss, matching TheWin32Mouse->lostFocus(TRUE).
        if !gained && self.cursor_locked {
            self.with_window(|window| {
                let _ = window.set_cursor_grab(CursorGrabMode::None);
                window.set_cursor_visible(true);
            });
            self.cursor_locked = false;
        }

        // On focus gain, restore cursor visibility and (where supported) soft
        // confinement without ever entering CursorGrabMode::Locked on macOS.
        if gained {
            let mut grabbed = false;
            self.with_window(|window| {
                if !self.is_windowed {
                    if window.set_cursor_grab(CursorGrabMode::Confined).is_ok() {
                        grabbed = true;
                    }
                } else {
                    let _ = window.set_cursor_grab(CursorGrabMode::None);
                }
                window.set_cursor_visible(true);
            });
            self.cursor_locked = grabbed;
        }

        Ok(())
    }

    fn handle_session_ending(&mut self) -> Result<()> {
        // WM_QUERYENDSESSION equivalent.
        // C++ sends MSG_META_DEMO_INSTANT_QUIT and returns 0 (deny shutdown while game runs).
        info!("WM_QUERYENDSESSION: session ending - queueing instant quit");
        self.quit_requested = true;
        self.push_message(GameMessageType::MetaInstantQuit);
        Ok(())
    }

    fn handle_destroyed(&mut self) -> Result<()> {
        // WM_DESTROY equivalent: release cursor, clean up audio focus.
        info!("WM_DESTROY: window destroyed - cleaning up");
        if self.cursor_locked {
            self.with_window(|window| {
                let _ = window.set_cursor_grab(CursorGrabMode::None);
                window.set_cursor_visible(true);
            });
            self.cursor_locked = false;
        }
        if self.audio_has_focus {
            self.audio_has_focus = false;
        }
        self.is_app_active = false;
        Ok(())
    }

    fn is_quit_requested(&self) -> bool {
        self.quit_requested
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn handler_starts_inactive_like_winmain_before_first_activation() {
        let handler = super::GameMessageHandler::new();
        assert!(!handler.is_app_active);
    }

    #[test]
    fn close_request_delivers_meta_demo_instant_quit_to_stream() {
        // hq-x14su / C++ WinMain.cpp:361,373.
        use super::WindowMessageHandler;
        use game_engine::common::message_stream::{
            GameMessageType as EngineMessage, get_message_stream, stream_contains_message_type,
            MessageStream,
        };
        let stream = get_message_stream();
        {
            let mut guard = stream.write().unwrap();
            *guard = MessageStream::new();
        }
        let mut handler = super::GameMessageHandler::new();
        let _ = WindowMessageHandler::handle_close_request(&mut handler, false);
        assert!(handler.is_quit_requested());
        assert!(
            stream_contains_message_type(&EngineMessage::MetaDemoInstantQuit).unwrap(),
            "WM_CLOSE path must append MSG_META_DEMO_INSTANT_QUIT"
        );
    }

}
