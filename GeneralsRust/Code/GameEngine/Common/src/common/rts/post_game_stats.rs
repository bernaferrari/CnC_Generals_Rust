//! Post-Game Statistics System
//!
//! Comprehensive statistics screen data for end-of-game analysis.
//! Player statistics for display in post-game screens and replays.

use std::collections::HashMap;
use std::time::Duration;

/// Maximum number of players in a game
pub const MAX_PLAYERS: usize = 8;

/// Game result for a player
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameResult {
    Victory,
    Defeat,
    Draw,
    Disconnected,
    Observer,
}

