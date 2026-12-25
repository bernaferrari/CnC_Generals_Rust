//! Science UI and Notification System
//!
//! Provides UI data structures and notification helpers for the science/rank system.
//! This includes:
//! - Level-up notification data
//! - Science purchase UI data
//! - Available science calculations for UI display
//! - Rank progress information

use crate::common::*;
use crate::player::{Player, ScienceVec};
use game_engine::common::rts::{SCIENCE_INVALID, ScienceType};

/// Rank progress information for UI display
#[derive(Debug, Clone)]
pub struct RankProgressInfo {
    /// Current rank level
    pub current_level: Int,
    /// Current rank name
    pub current_rank_name: String,
    /// Current skill points
    pub current_skill_points: Int,
    /// Skill points needed for current level
    pub current_level_threshold: Int,
    /// Skill points needed for next level (None if at max)
    pub next_level_threshold: Option<Int>,
    /// Next rank name (None if at max)
    pub next_rank_name: Option<String>,
    /// Progress to next level (0.0 to 1.0, or 1.0 if at max)
    pub progress_percentage: Real,
}

impl RankProgressInfo {
    /// Calculate from player state
    pub fn from_player(player: &Player) -> Option<Self> {
        let rank_arc = player.rank_catalog().store();
        let rank_store = rank_arc.read();
        let current_level = player.get_rank_level();
        let current_skill_points = player.get_skill_points();

        // Get current rank info
        let current_rank = rank_store.get_rank_info(current_level as usize)?;
        let current_level_threshold = current_rank.skill_points_needed;

        // Try to get next rank info
        let (next_level_threshold, next_rank_name, progress_percentage) =
            if let Some(next_rank) = rank_store.get_rank_info((current_level + 1) as usize) {
                let next_threshold = next_rank.skill_points_needed;
                let points_in_level = current_skill_points - current_level_threshold;
                let points_needed = next_threshold - current_level_threshold;

                let progress = if points_needed > 0 {
                    (points_in_level as Real / points_needed as Real).clamp(0.0, 1.0)
                } else {
                    1.0
                };

                (
                    Some(next_threshold),
                    Some(next_rank.rank_name.to_string()),
                    progress,
                )
            } else {
                // At max rank
                (None, None, 1.0)
            };

        Some(Self {
            current_level,
            current_rank_name: current_rank.rank_name.to_string(),
            current_skill_points,
            current_level_threshold,
            next_level_threshold,
            next_rank_name,
            progress_percentage,
        })
    }

}

