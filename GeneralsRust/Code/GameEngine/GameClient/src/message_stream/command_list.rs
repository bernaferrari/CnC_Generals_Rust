//! Command List Implementation
//!
//! The CommandList is the final set of messages that have made their way through
//! all of the Translators of the MessageStream, and reached the end.
//! This set of commands will be executed by the GameLogic on its next iteration.

use super::game_message::*;
use super::message_stream::{GameMessageList, SubsystemInterface};
use log::{debug, error, info, warn};
use std::collections::LinkedList;
use std::sync::{Arc, RwLock};

/// The CommandList manages messages ready for execution by the game logic
pub struct CommandList {
    base: GameMessageList,
    max_commands_per_frame: usize,
    commands_processed_this_frame: usize,
}

impl CommandList {
    pub fn new() -> Self {
        Self {
            base: GameMessageList::new(),
            max_commands_per_frame: 1000, // Reasonable default limit
            commands_processed_this_frame: 0,
        }
    }

    /// Create a new CommandList with a specific command limit per frame
    pub fn with_limit(max_commands_per_frame: usize) -> Self {
        Self {
            base: GameMessageList::new(),
            max_commands_per_frame,
            commands_processed_this_frame: 0,
        }
    }

    /// Add a single message to the end of the command list
    pub fn append_message(&mut self, message: GameMessage) {
        debug!(
            "Appending single message to command list: {}",
            message.get_command_as_string()
        );
        self.base.append_message(message);
    }

    /// Check if there are commands ready for execution
    pub fn has_commands(&self) -> bool {
        self.commands_processed_this_frame < self.max_commands_per_frame
            && self.base.message_count() > 0
    }

    /// Reset the per-frame command counter (should be called each frame)
    pub fn reset_frame_counter(&mut self) {
        if self.commands_processed_this_frame > 0 {
            debug!(
                "Resetting frame counter. Processed {} commands last frame",
                self.commands_processed_this_frame
            );
        }
        self.commands_processed_this_frame = 0;
    }

    /// Get statistics about the current command list
    pub fn get_statistics(&self) -> CommandListStatistics {
        let mut stats = CommandListStatistics::default();
        stats.total_commands = self.base.message_count();
        stats.commands_processed_this_frame = self.commands_processed_this_frame;
        stats.max_commands_per_frame = self.max_commands_per_frame;

        // Count different types of commands
        for message in self.base.iter() {
            match message.get_type() {
                GameMessageType::DoMoveTo(_)
                | GameMessageType::DoAttackMoveTo(_)
                | GameMessageType::DoForceMoveTO(_) => {
                    stats.movement_commands += 1;
                }
                GameMessageType::DoAttackObject(_)
                | GameMessageType::DoForceAttackObject(_)
                | GameMessageType::DoForceAttackGround(_) => {
                    stats.combat_commands += 1;
                }
                GameMessageType::DozerConstruct(_, _, _)
                | GameMessageType::DozerConstructLine(_, _, _, _)
                | GameMessageType::QueueUnitCreate(_, _) => {
                    stats.construction_commands += 1;
                }
                _ => {
                    stats.other_commands += 1;
                }
            }
        }

        stats
    }

    /// Snapshot all pending messages without consuming them.
    pub fn snapshot_messages(&self) -> Vec<GameMessage> {
        self.base.iter().cloned().collect()
    }

    /// Retain messages based on a predicate (in-place).
    pub fn retain_messages<F>(&mut self, mut keep: F)
    where
        F: FnMut(&GameMessage) -> bool,
    {
        let mut all_messages: Vec<_> = self.base.take_all_messages().into_iter().collect();
        all_messages.retain(|msg| keep(msg));
        for msg in all_messages {
            self.base.append_message(msg);
        }
    }

    /// Destroy all messages (implementation of the original C++ method)
    fn destroy_all_messages(&mut self) {
        debug!("Destroying all messages in command list");
        self.base.clear();
        self.commands_processed_this_frame = 0;
    }
}

impl Default for CommandList {
    fn default() -> Self {
        Self::new()
    }
}

impl SubsystemInterface for CommandList {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        info!("Initializing CommandList");
        self.base.init()
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        info!("Resetting CommandList");
        self.destroy_all_messages();
        self.base.reset()
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        // Reset the frame counter each update
        self.reset_frame_counter();
        Ok(())
    }
}

/// Statistics about the current state of the command list
#[derive(Debug, Default, Clone)]
pub struct CommandListStatistics {
    pub total_commands: usize,
    pub commands_processed_this_frame: usize,
    pub max_commands_per_frame: usize,
    pub movement_commands: usize,
    pub combat_commands: usize,
    pub construction_commands: usize,
    pub other_commands: usize,
}

/// This application's command list (C++ `TheCommandList`, created once by
/// `GameEngine::init` and never reset). It lives in the application channels
/// shared by every `CommonServices` bag of one game, so each game instance
/// has its own list.
pub fn get_command_list() -> Arc<RwLock<CommandList>> {
    let shared = game_engine::common::common_services::common_services()
        .application
        .extension(|| RwLock::new(CommandList::new()));
    shared
}

/// Convenience function to check if there are pending commands
pub fn has_pending_commands() -> Result<bool, Box<dyn std::error::Error>> {
    let command_list_arc = get_command_list();
    let command_list = command_list_arc
        .read()
        .map_err(|_| "Failed to acquire command list lock")?;
    Ok(command_list.has_commands())
}

#[cfg(test)]
mod tests {
    use super::*;

}
