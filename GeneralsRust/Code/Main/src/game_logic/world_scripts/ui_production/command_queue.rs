//! Host command-queue admission, replay flush, and synchronous drain helpers.
#![allow(unused_imports, non_snake_case)]
use super::*;

impl GameLogic {
    /// Admit a command from user/UI input into the authoritative queue.
    /// Admission records the input but does not execute it; the logic-frame
    /// command phase (or an explicit test/harness drain) owns execution.
    pub fn queue_command(&mut self, command: crate::command_system::GameCommand) {
        log::trace!("Queuing command: {:?}", command.command_type);
        self.record_input_command(&command);
        self.command_queue.push_back(command);
    }

    /// Process queued commands
    /// True when command queue has pending authority work.
    #[inline]
    pub fn has_pending_commands(&self) -> bool {
        !self.command_queue.is_empty()
    }

    pub(crate) fn process_commands_if_needed_with_effects(
        &mut self,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        // C++ Player::update posts MSG_ENABLE_RETALIATION_MODE once per second.
        self.dispatch_tick();
        if self.command_queue.is_empty() {
            return false;
        }
        self.process_commands_with_effects(ui);
        true
    }

    /// Legacy/test-only effects-lending implementation of the synchronous
    /// queue-and-drain compatibility path. Never use it for real user input.
    pub(crate) fn queue_and_process_command_with_effects(
        &mut self,
        command: crate::command_system::GameCommand,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        self.queue_command(command);
        self.process_commands_if_needed_with_effects(ui)
    }

    /// Explicit synchronous command drain for tests and runtime harnesses.
    /// The driving frame schedule calls the command-phase path instead of
    /// treating input-time admission as execution authority.
    pub fn process_commands(&mut self) {
        self.process_commands_with_effects(&mut Default::default());
    }

    /// The driving native phase lends UI across each queued command and its
    /// immediate factory callbacks. Recorder/replay admission stays in order.
    pub(crate) fn process_commands_with_effects(
        &mut self,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        // The recorder observes this driving world even outside a full tick.
        let state_crc = if self.timing.replay_pending.logic_crc_due_owned(self.timing.frame) {
            self.logic_crc()
        } else {
            0
        };
        let local_player_index = self.local_player_id().map_or(-1, |id| id as i32);
        self.timing.replay_pending.flush_owned(
            self.timing.frame,
            &mut self.command_queue,
            state_crc,
            local_player_index,
            None,
        );
        while let Some(command) = self.command_queue.pop_front() {
            self.execute_command_with_effects(command, ui.reborrow());
        }
    }
    // Explicit UI-only adapter for standalone callers; native roots lend both domains.
    #[cfg(test)]
    pub(crate) fn process_commands_with_ui(
        &mut self,
        ui: &mut Option<&mut dyn crate::game_logic::ScriptUiEffects>,
    ) {
        let mut effects = crate::game_logic::ScriptPresentationEffects {
            pristine_bones: None,
            script_events: None,
            partition: None,
            pose_triggers: None,
            audio: None,
            terrain: None,
            ui: ui
                .as_mut()
                .map(|ui| &mut **ui as &mut dyn crate::game_logic::ScriptUiEffects),
            #[cfg(feature = "game_client")]
            headless_particles: None,
            view: None,
        };
        self.process_commands_with_effects(&mut effects)
    }
}
