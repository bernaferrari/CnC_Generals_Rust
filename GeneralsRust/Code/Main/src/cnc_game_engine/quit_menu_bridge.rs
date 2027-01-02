//! Pausing, restarting and leaving an offline match from the pause menu.
//! The client owns the menu's visibility; Main owns the simulation it pauses.

use super::*;

impl CnCGameEngine {
    /// C++ `MSG_META_OPTIONS -> ToggleQuitMenu()`. False when this match has
    /// no pause menu of its own.
    pub(super) fn host_toggle_retail_quit_menu(&mut self) -> Result<bool, String> {
        if !matches!(self.transition.current_state, GameState::InGame)
            || !self.host_quit_menu_bridge_is_offline()
        {
            return Ok(false);
        }
        let ending = self.game_logic.owned_script_game_ending();
        let toggled = self.with_receiving_menu_effects(|effects| {
            game_client::gui::callbacks::toggle_quit_menu(ending, effects)
        })?;
        if toggled {
            self.host_tick_quit_menu_bridge()?;
        }
        Ok(true)
    }

    /// Pause while the menu is up, and resume, restart or leave once it closes.
    pub(crate) fn host_tick_quit_menu_bridge(&mut self) -> Result<(), String> {
        if !matches!(self.transition.current_state, GameState::InGame)
            || !self.host_quit_menu_bridge_is_offline()
        {
            self.pause.quit_menu_host_active = false;
            return Ok(());
        }
        if self.control.game_client.quit_menu_visible() {
            self.pause.quit_menu_host_active = true;
            self.host_set_paused(true);
            return Ok(());
        }
        // Another owner may have paused the match for its own reasons.
        if !std::mem::take(&mut self.pause.quit_menu_host_active) {
            return Ok(());
        }
        // C++ `restartMissionMenu()` appends MSG_NEW_GAME with gameMode,
        // difficulty and rankPoints (QuitMenu.cpp:211-216). Restart from that
        // message, so a Challenge general and the difficulty survive.
        if let Some(dispatch) =
            Self::take_new_game_dispatch_from_common_stream(self.control.game_client.message_stream_mut())
        {
            self.host_set_paused(false);
            self.host_restart_mission_from_dispatch(dispatch)?;
            return Ok(());
        }
        // C++ `exitQuitMenu()` appends MSG_CLEAR_GAME_DATA. Scripted victory
        // and defeat use the same consumer.
        if self.host_consume_clear_game_data()? {
            return Ok(());
        }
        self.host_set_paused(false);
        Ok(())
    }

    fn host_quit_menu_bridge_is_offline(&self) -> bool {
        !matches!(
            self.match_view.game_mode,
            Some(
                crate::game_logic::GameMode::Multiplayer
                    | crate::game_logic::GameMode::Internet
                    | crate::game_logic::GameMode::Lan
            )
        )
    }
}
