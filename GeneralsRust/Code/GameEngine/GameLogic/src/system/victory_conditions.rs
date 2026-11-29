//! VICTORY CONDITIONS AND SCORE TRACKING
//!
//! Complete victory/defeat detection and score system based on:
//! - /GeneralsMD/Code/GameEngine/Include/GameLogic/VictoryConditions.h
//! - /GeneralsMD/Code/GameEngine/Source/GameLogic/VictoryConditions.cpp
//! - /GeneralsMD/Code/GameEngine/Include/Common/ScoreKeeper.h
//!
//! This module handles:
//! - Victory condition checking
//! - Defeat/elimination detection
//! - Score tracking per player
//! - Game end states
//!
//! The implementation now lives in `generals-sim`; this module keeps the
//! original import surface plus the host census helper that used to read the
//! runtime player list from inside `auto_eliminate_players`.

pub use generals_sim::victory_conditions::*;

use crate::system::player_init::PlayerIndex;
use std::collections::HashMap;

/// Build the runtime player census from the runtime player list.
///
/// Keyed by player index: `(unit_count, building_count, has_any_objects)`.
/// This is the query `auto_eliminate_players` used to perform ambiently via
/// `crate::player::player_list()`; callers now pass the census explicitly.
pub(crate) fn runtime_player_census() -> HashMap<PlayerIndex, (usize, usize, bool)> {
    let mut runtime_census = HashMap::new();

    let player_list_arc = crate::player::player_list();
    if let Ok(runtime_players) = player_list_arc.read() {
        for runtime_player_arc in runtime_players.iter() {
            let Ok(runtime_player) = runtime_player_arc.read() else {
                continue;
            };

            let index = runtime_player.get_player_index();
            if index < 0 {
                continue;
            }

            let unit_count = if runtime_player.has_any_units() { 1 } else { 0 };
            let building_count = if runtime_player.has_any_buildings_counts_for_victory() {
                1
            } else {
                0
            };
            let has_any_objects = runtime_player.has_any_objects();
            runtime_census.insert(
                index as usize,
                (unit_count, building_count, has_any_objects),
            );
        }
    }

    runtime_census
}
