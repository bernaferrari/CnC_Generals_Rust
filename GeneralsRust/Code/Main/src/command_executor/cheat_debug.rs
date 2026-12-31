//! Radar camera jumps and invalid-command helper.
#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;

impl<'a> CommandExecutor<'a> {
    /// Direct camera jump to requested radar location (e.g., from replay/HUD ping).
    pub(super) fn execute_view_radar_at(&mut self, position: Vec3) -> CommandResult {
        match self.game_logic.request_player_camera_look_at_with_effects(position, &mut self.ui) {
            Ok(()) => CommandResult::Success,
            Err(error) => {
                warn!("camera LookAt admission: {error}");
                CommandResult::InvalidCommand
            }
        }
    }

    /// Mirror CommandSystem routing: request camera snap to last radar event.
    pub(super) fn execute_view_last_radar_event(&mut self) -> CommandResult {
        if let Some(position) = self.game_logic.last_the_radar_event_host_position() {
            self.execute_view_radar_at(position)
        } else {
            CommandResult::InvalidCommand
        }
    }

    pub(super) fn execute_invalid_command(&self) -> CommandResult {
        warn!("Invalid command type received");
        CommandResult::InvalidCommand
    }
}
