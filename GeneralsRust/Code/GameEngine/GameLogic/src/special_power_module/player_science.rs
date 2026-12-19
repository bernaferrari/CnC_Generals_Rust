//! Player Science and Rank System for Special Powers
//!
//! Manages player rank progression and science unlocks that gate special power availability.
//! Matches C++ Player class science system and rank progression.

use crate::common::*;
use std::collections::HashMap;

/// Player rank levels (matches C++ general rank system)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PlayerRank {
    Recruit = 0,
    Veteran = 1,
    Elite = 2,
    Heroic = 3,
}

/// Player science/technology system
/// Tracks researched technologies and purchased upgrades
#[derive(Debug, Clone)]
pub struct PlayerScience {
    /// Player ID
    pub player_id: ObjectID,
    /// Current player rank
    pub rank: PlayerRank,
    /// Current experience points
    pub experience: Int,
    /// Unlocked sciences/technologies (by name)
    pub sciences: HashMap<AsciiString, bool>,
}

impl PlayerScience {
    /// Check if player has specific science
    /// Matches C++ Player::hasScience(const ScienceType *)
    pub fn has_science(&self, science_name: &str) -> bool {
        self.sciences
            .get(&AsciiString::from(science_name))
            .copied()
            .unwrap_or(false)
    }

    /// Check if player has all required sciences
    pub fn has_all_sciences(&self, required: &[AsciiString]) -> bool {
        required
            .iter()
            .all(|sci| self.has_science(&sci.to_string()))
    }
}

/// Manager for all player science systems
#[derive(Debug)]
pub struct PlayerScienceManager {
    players: HashMap<ObjectID, PlayerScience>,
}

impl PlayerScienceManager {
    pub fn new() -> Self {
        Self {
            players: HashMap::new(),
        }
    }

    /// Get player science
    pub fn get_player(&self, player_id: ObjectID) -> Option<&PlayerScience> {
        self.players.get(&player_id)
    }
}

impl Default for PlayerScienceManager {
    fn default() -> Self {
        Self::new()
    }
}

pub fn initialize_player_science() {}

pub fn get_player_science_manager() -> Option<
    game_engine::common::owned_lock::ProjectedRwLock<
        crate::system::engine_stores::SpecialPowerStores,
        PlayerScienceManager,
    >,
> {
    Some(crate::system::engine_stores::active_services().player_science())
}
