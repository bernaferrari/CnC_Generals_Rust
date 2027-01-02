#![allow(missing_docs)]

//! Message Stream Implementation
//!
//! An ordered queue of messages. Producers append; the owner drains it once per frame.

use super::game_message::*;
use log::{debug, error, info, warn};
use std::collections::LinkedList;
use std::sync::{Arc, RwLock};

/// Display camera values used to project world positions onto the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenProjectionCamera {
    pub view_matrix: [f32; 16],
    pub projection_matrix: [f32; 16],
    pub camera_position: [f32; 3],
    pub viewport_origin: [i32; 2],
    pub viewport_size: [i32; 2],
}

/// CommandXlat graphics commands whose marker flag belongs to GameLogic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicsMetaAction {
    ToggleBehindBuildings,
    ToggleLowerDetails,
}

/// Rank/science operations that must run on the world receiving this input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceivingRankScienceAction {
    AddPurchasePoint,
    GrantAllSciences,
    GiveRank,
    TakeRank,
    /// An authored script's absolute rank target.
    SetRank(u32),
    AddSkillPoints(i32),
}
/// Immediate presentation callbacks from the receiving native player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceivingRankScienceUi {
    ScienceAdded,
    RankChanged { purchase_points: i32 },
    PurchasePointsChanged { purchase_points: i32 },
}

/// Base functionality for message lists
pub trait SubsystemInterface {
    /// Initialize the subsystem
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>>;

    /// Reset the subsystem
    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>>;

    /// Update the subsystem (called each frame)
    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>>;
}

/// Base class for game message lists
pub struct GameMessageList {
    messages: LinkedList<GameMessage>,
}

impl GameMessageList {
    pub fn new() -> Self {
        Self {
            messages: LinkedList::new(),
        }
    }

    /// Add message to end of the list
    pub fn append_message(&mut self, msg: GameMessage) {
        debug!("Appending message: {}", msg.get_command_as_string());
        self.messages.push_back(msg);
    }

    /// Check if the list contains a message of the specified type
    pub fn contains_message_of_type(&self, message_type: &GameMessageType) -> bool {
        self.messages.iter().any(|msg| {
            // Compare discriminants for enum equality
            std::mem::discriminant(msg.get_type()) == std::mem::discriminant(message_type)
        })
    }

    /// Get the number of messages in the list
    pub fn message_count(&self) -> usize {
        self.messages.len()
    }

    /// Clear all messages
    pub fn clear(&mut self) {
        debug!("Clearing {} messages from list", self.messages.len());
        self.messages.clear();
    }

    /// Get an iterator over all messages
    pub fn iter(&self) -> std::collections::linked_list::Iter<'_, GameMessage> {
        self.messages.iter()
    }

    /// Get a mutable iterator over all messages
    pub fn iter_mut(&mut self) -> std::collections::linked_list::IterMut<'_, GameMessage> {
        self.messages.iter_mut()
    }

    /// Take all messages and return them, leaving the list empty
    pub fn take_all_messages(&mut self) -> LinkedList<GameMessage> {
        std::mem::replace(&mut self.messages, LinkedList::new())
    }
}

impl Default for GameMessageList {
    fn default() -> Self {
        Self::new()
    }
}

impl SubsystemInterface for GameMessageList {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        debug!("Initializing GameMessageList");
        Ok(())
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        debug!("Resetting GameMessageList");
        self.clear();
        Ok(())
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        // Base implementation does nothing
        Ok(())
    }
}

/// Messages waiting for their owner to drain them, oldest first.
pub struct MessageStream {
    base: GameMessageList,
}

impl MessageStream {
    pub fn new() -> Self {
        Self {
            base: GameMessageList::new(),
        }
    }

    /// Append a message of the specified type to the end of the stream
    pub fn append_message(&mut self, message_type: GameMessageType) -> &mut GameMessage {
        let msg = GameMessage::new(message_type);
        self.base.append_message(msg);
        // Return a reference to the last message
        self.base
            .messages
            .back_mut()
            .expect("append_message pushed a message")
    }

    /// Append a message materialized by a synchronous receiving callback.
    pub fn append_message_value(&mut self, message: GameMessage) {
        self.base.append_message(message);
    }

    /// Get the number of messages currently in the stream
    pub fn message_count(&self) -> usize {
        self.base.message_count()
    }

    /// Check if the stream contains a message of the specified type
    pub fn contains_message_of_type(&self, message_type: &GameMessageType) -> bool {
        self.base.contains_message_of_type(message_type)
    }

    /// Visit messages in order and unlink only those handled by the caller.
    /// As with C++ MessageStream::removeMessage, other messages keep their
    /// original sender, arguments and launch data. Returns whether any were consumed.
    pub fn consume_messages(&mut self, mut consume: impl FnMut(&GameMessage) -> bool) -> bool {
        self.base.messages.extract_if(|message| consume(message)).count() != 0
    }

    /// Remove and return every queued message, oldest first.
    pub fn take_messages(&mut self) -> Vec<GameMessage> {
        std::mem::take(&mut self.base.messages).into_iter().collect()
    }

    /// Clear all messages from the stream
    pub fn clear_messages(&mut self) {
        self.base.clear();
    }

    /// Get access to the underlying message list
    pub fn get_messages(&self) -> &GameMessageList {
        &self.base
    }
}

impl Default for MessageStream {
    fn default() -> Self {
        Self::new()
    }
}

impl SubsystemInterface for MessageStream {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        info!("Initializing MessageStream");
        self.base.init()
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        info!("Resetting MessageStream");
        self.base.reset()?;
        Ok(())
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        // C++ MessageStream::update is empty; propagate is owned by GameEngine::update.
        Ok(())
    }
}

/// This application's message stream (C++ `TheMessageStream`): owned by the
/// application channels every `CommonServices` bag of one game shares, so
/// each game instance has its own stream.
pub fn get_message_stream() -> Arc<RwLock<MessageStream>> {
    Arc::clone(&crate::common::common_services::common_services().application.message_stream)
}

/// Convenience function to append a message to the global stream
pub fn append_message_to_stream(
    message_type: GameMessageType,
) -> Result<(), Box<dyn std::error::Error>> {
    let stream_arc = get_message_stream();
    let mut stream = stream_arc
        .write()
        .map_err(|_| "Failed to acquire message stream lock")?;
    stream.append_message(message_type);
    Ok(())
}

/// Convenience function to check if the global stream contains a message type
pub fn stream_contains_message_type(
    message_type: &GameMessageType,
) -> Result<bool, Box<dyn std::error::Error>> {
    let stream_arc = get_message_stream();
    let stream = stream_arc
        .read()
        .map_err(|_| "Failed to acquire message stream lock")?;
    Ok(stream.contains_message_of_type(message_type))
}

#[cfg(test)]
#[path = "stream_tests.rs"]
mod tests;
