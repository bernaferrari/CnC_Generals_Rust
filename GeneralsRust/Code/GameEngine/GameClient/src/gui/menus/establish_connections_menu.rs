//! EstablishConnectionsMenu
//!
//! This module handles the connection establishment menu that appears when
//! setting up network games. It manages player connection status and
//! displays connection progress information.

use crate::gui::{GameWindow, WindowManager, WindowMessage, WindowMsgData, WindowMsgHandled};
use log::{debug, error, warn};
use std::cell::RefCell;
use std::rc::Rc;

/// Maximum number of player slots supported
const MAX_SLOTS: usize = 8;

/// Connection state types for network players
#[derive(Debug, Clone, PartialEq)]
pub enum NATConnectionState {
    WaitingForManglerResponse,
    WaitingForMangledPort,
    WaitingForResponse,
    Done,
    Failed,
    WaitingToBegin,
}

/// Menu state for the EstablishConnectionsMenu
#[derive(Debug, Clone, PartialEq)]
pub enum EstablishConnectionsMenuState {
    ScreenOn,
    ScreenOff,
}

/// The EstablishConnectionsMenu manages the network connection setup screen
pub struct EstablishConnectionsMenu {
    /// Root window for the menu.
    window: Option<Rc<RefCell<GameWindow>>>,

    /// Cached player name controls.
    player_name_controls: Vec<Option<Rc<RefCell<GameWindow>>>>,

    /// Cached player status controls.
    player_status_controls: Vec<Option<Rc<RefCell<GameWindow>>>>,

    /// Quit button control.
    quit_button: Option<Rc<RefCell<GameWindow>>>,

    /// Current menu state
    menu_state: EstablishConnectionsMenuState,

    /// Control names for player ready buttons
    player_ready_control_names: [&'static str; MAX_SLOTS],

    /// Control names for player name displays
    player_name_control_names: [&'static str; MAX_SLOTS],

    /// Control names for player status displays
    player_status_control_names: [&'static str; MAX_SLOTS],

    /// Cached player display names for slots
    player_names: Vec<String>,

    /// Cached player connection status for slots
    player_statuses: Vec<NATConnectionState>,

    /// Whether the menu initiated a local abort
    aborted: bool,
}

impl EstablishConnectionsMenu {
    /// Create a new EstablishConnectionsMenu instance
    pub fn new() -> Self {
        debug!("Creating new EstablishConnectionsMenu");

        Self {
            window: None,
            player_name_controls: Vec::with_capacity(MAX_SLOTS),
            player_status_controls: Vec::with_capacity(MAX_SLOTS),
            quit_button: None,
            menu_state: EstablishConnectionsMenuState::ScreenOff,
            player_ready_control_names: [
                "EstablishConnectionsScreen.wnd:ButtonAccept1",
                "EstablishConnectionsScreen.wnd:ButtonAccept2",
                "EstablishConnectionsScreen.wnd:ButtonAccept3",
                "EstablishConnectionsScreen.wnd:ButtonAccept4",
                "EstablishConnectionsScreen.wnd:ButtonAccept5",
                "EstablishConnectionsScreen.wnd:ButtonAccept6",
                "EstablishConnectionsScreen.wnd:ButtonAccept7",
                "",
            ],
            player_name_control_names: [
                "EstablishConnectionsScreen.wnd:StaticPlayer1Name",
                "EstablishConnectionsScreen.wnd:StaticPlayer2Name",
                "EstablishConnectionsScreen.wnd:StaticPlayer3Name",
                "EstablishConnectionsScreen.wnd:StaticPlayer4Name",
                "EstablishConnectionsScreen.wnd:StaticPlayer5Name",
                "EstablishConnectionsScreen.wnd:StaticPlayer6Name",
                "EstablishConnectionsScreen.wnd:StaticPlayer7Name",
                "",
            ],
            player_status_control_names: [
                "EstablishConnectionsScreen.wnd:StaticPlayer1Status",
                "EstablishConnectionsScreen.wnd:StaticPlayer2Status",
                "EstablishConnectionsScreen.wnd:StaticPlayer3Status",
                "EstablishConnectionsScreen.wnd:StaticPlayer4Status",
                "EstablishConnectionsScreen.wnd:StaticPlayer5Status",
                "EstablishConnectionsScreen.wnd:StaticPlayer6Status",
                "EstablishConnectionsScreen.wnd:StaticPlayer7Status",
                "",
            ],
            player_names: vec![String::new(); MAX_SLOTS],
            player_statuses: vec![NATConnectionState::WaitingToBegin; MAX_SLOTS],
            aborted: false,
        }
    }

    /// Abort the game gracefully
    ///
    /// As noted in the original C++ code: "It's really sad that this game isn't going to be played
    /// considering how difficult it is to even get a game going in the first place,
    /// especially one with more than two players."
    pub fn abort_game(
        &mut self,
        manager: &mut WindowManager,
        selected: Option<&mut GameWindow>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        warn!("Aborting game from EstablishConnectionsMenu - this is unfortunate!");

        self.aborted = true;
        self.menu_state = EstablishConnectionsMenuState::ScreenOff;

        self.hide_window(manager, selected);

        Ok(())
    }

    /// Set the player name for a given slot
    pub fn set_player_name(
        &mut self,
        slot: i32,
        name: &str,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if slot < 0 || slot as usize >= MAX_SLOTS {
            error!("Invalid slot number {} for setPlayerName", slot);
            return Err(format!("Invalid slot number: {}", slot).into());
        }

        debug!("Setting player name for slot {}: {}", slot, name);

        let control_name = self.player_name_control_names[slot as usize];
        if control_name.is_empty() {
            error!("No control name defined for slot {}", slot);
            return Err(format!("No control name for slot: {}", slot).into());
        }

        self.player_names[slot as usize] = name.to_string();
        self.update_player_name_control(slot as usize);

        Ok(())
    }

    /// Handle system messages for the establish connections window.
    pub fn system(
        &mut self,
        window: &mut GameWindow,
        msg: WindowMessage,
        data1: WindowMsgData,
        _data2: WindowMsgData,
        effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
    ) -> WindowMsgHandled {
        let target_name = if data1 != 0 {
            window
                .find_child_by_id(data1 as i32)
                .map(|child| child.borrow().get_name().to_string())
        } else {
            None
        };
        let name = target_name.as_deref().unwrap_or_else(|| window.get_name());

        if msg == WindowMessage::GadgetSelected
            && name == "EstablishConnectionsScreen.wnd:ButtonQuit"
        {
            if let Err(err) =
                effects.with_manager(|manager, _effects| self.abort_game(manager, Some(window)))
            {
                warn!("Failed to abort establish connections menu: {}", err);
            }
            return WindowMsgHandled::Handled;
        }

        WindowMsgHandled::Ignored
    }

    fn hide_window(&mut self, manager: &mut WindowManager, selected: Option<&mut GameWindow>) {
        if let Some(window) = self.window.take() {
            let _ = manager.hide_window_with_selected(&window, true, selected);
            let _ = manager.destroy_window(window);
        }
        self.player_name_controls.clear();
        self.player_status_controls.clear();
        self.quit_button = None;
    }

    fn update_player_name_control(&mut self, slot: usize) {
        if slot >= self.player_names.len() {
            return;
        }
        let name = self.player_names[slot].clone();
        if let Some(control) = self
            .player_name_controls
            .get(slot)
            .and_then(|control| control.as_ref())
        {
            let mut control = control.borrow_mut();
            if let Some(text) = control.static_text_mut() {
                text.set_text(name.clone());
            }
            let _ = control.set_text(&name);
        }
    }

    /// Get cached player name for a slot
    pub fn get_player_name(&self, slot: usize) -> Option<&str> {
        if slot >= MAX_SLOTS {
            return None;
        }
        let name = &self.player_names[slot];
        if name.is_empty() {
            None
        } else {
            Some(name.as_str())
        }
    }

    /// Get cached status for a slot
    pub fn get_player_status(&self, slot: usize) -> Option<&NATConnectionState> {
        self.player_statuses.get(slot)
    }

    /// Check if the menu is currently active (screen on)
    pub fn is_active(&self) -> bool {
        matches!(self.menu_state, EstablishConnectionsMenuState::ScreenOn)
    }

}

impl Default for EstablishConnectionsMenu {
    fn default() -> Self {
        Self::new()
    }
}

/// Global instance of the EstablishConnectionsMenu
///
/// This mirrors the C++ TheEstablishConnectionsMenu singleton pattern.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_set_player_name_valid_slot() {
        crate::test_support::ensure_ambient_host();
        let mut menu = EstablishConnectionsMenu::new();
        let result = menu.set_player_name(0, "TestPlayer");
        assert!(result.is_ok());
    }

    #[test]
    fn test_set_player_name_invalid_slot() {
        crate::test_support::ensure_ambient_host();
        let mut menu = EstablishConnectionsMenu::new();
        let result = menu.set_player_name(-1, "TestPlayer");
        assert!(result.is_err());

        let result = menu.set_player_name(MAX_SLOTS as i32, "TestPlayer");
        assert!(result.is_err());
    }

}
