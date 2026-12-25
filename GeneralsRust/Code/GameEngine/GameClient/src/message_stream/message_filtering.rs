#![allow(missing_docs)]

//! Message Filtering and Broadcast Systems
//!
//! This module provides filtering, routing, and broadcast capabilities for the
//! message stream system, enabling selective message delivery and network routing.

use super::game_message::*;
use log::{debug, info, warn};
use std::collections::{HashMap, HashSet};

/// Message priority levels for routing and processing
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum MessagePriority {
    Critical = 0, // Must be processed immediately
    High = 1,     // Process before normal messages
    #[default]
    Normal = 2, // Standard priority
    Low = 3,      // Can be delayed if needed
    Background = 4, // Process when idle
}

/// Message filter criteria
#[derive(Debug, Clone)]
pub struct MessageFilter {
    /// Include only messages from these players (None = all players)
    pub player_filter: Option<HashSet<i32>>,
    /// Include only these message types (None = all types)
    pub type_filter: Option<HashSet<std::mem::Discriminant<GameMessageType>>>,
    /// Minimum priority level to accept
    pub min_priority: MessagePriority,
    /// Custom filter function
    pub custom_filter: Option<fn(&GameMessage) -> bool>,
}

impl MessageFilter {
    /// Create a new filter that accepts all messages
    pub fn accept_all() -> Self {
        Self {
            player_filter: None,
            type_filter: None,
            min_priority: MessagePriority::Background,
            custom_filter: None,
        }
    }

    /// Check if a message passes this filter
    pub fn matches(&self, message: &GameMessage, priority: MessagePriority) -> bool {
        // Check priority
        if priority > self.min_priority {
            return false;
        }

        // Check player filter
        if let Some(ref players) = self.player_filter {
            if !players.contains(&message.get_player_index()) {
                return false;
            }
        }

        // Check type filter
        if let Some(ref types) = self.type_filter {
            let msg_discriminant = std::mem::discriminant(message.get_type());
            if !types.contains(&msg_discriminant) {
                return false;
            }
        }

        // Check custom filter
        if let Some(filter_fn) = self.custom_filter {
            if !filter_fn(message) {
                return false;
            }
        }

        true
    }

    /// Add a player to the filter
    pub fn add_player(&mut self, player: i32) {
        if let Some(ref mut players) = self.player_filter {
            players.insert(player);
        } else {
            let mut set = HashSet::new();
            set.insert(player);
            self.player_filter = Some(set);
        }
    }

    /// Remove a player from the filter
    pub fn remove_player(&mut self, player: i32) {
        if let Some(ref mut players) = self.player_filter {
            players.remove(&player);
        }
    }

}

impl Default for MessageFilter {
    fn default() -> Self {
        Self::accept_all()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_message_filter() {
        crate::test_support::ensure_ambient_host();
        let mut filter = MessageFilter::accept_all();

        let msg1 = GameMessage::with_player(GameMessageType::Invalid, 0);
        let msg2 = GameMessage::with_player(GameMessageType::Invalid, 1);

        assert!(filter.matches(&msg1, MessagePriority::Normal));
        assert!(filter.matches(&msg2, MessagePriority::Normal));

        // Add player filter
        filter.add_player(0);
        assert!(filter.matches(&msg1, MessagePriority::Normal));
        assert!(!filter.matches(&msg2, MessagePriority::Normal));
    }

}
