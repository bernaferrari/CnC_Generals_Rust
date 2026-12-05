//! Player and team snapshot types.

use crate::command_system::SpecialPowerType;
use crate::game_logic::{Resources, Team};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

/// Player state snapshot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerSnapshot {
    pub id: u32,
    pub name: String,
    pub general_name: String,
    pub shared_special_power_cooldowns: BTreeMap<SpecialPowerType, f32>,
    pub authored_special_power_timers: BTreeMap<String, f32>,
    pub team: Team,
    pub is_human: bool,
    pub is_active: bool,

    pub resources: Resources,
    pub population: PopulationInfo,
    pub tech_tree: TechTreeSnapshot,
    pub upgrades: Vec<String>,

    pub build_queue: Vec<String>,
    pub research_queue: Vec<String>,

    pub statistics: PlayerStatisticsSnapshot,
}

pub(super) fn validate_player_records(players: &[PlayerSnapshot]) -> SaveLoadResult<()> {
    let mut ids = HashSet::with_capacity(players.len());
    for player in players {
        if !ids.insert(player.id) {
            return Err(SaveLoadError::Corrupted(format!(
                "duplicate saved player {}", player.id
            )));
        }
        if player
            .shared_special_power_cooldowns
            .values()
            .chain(player.authored_special_power_timers.values())
            .any(|remaining| !remaining.is_finite())
        {
            return Err(SaveLoadError::Corrupted(format!(
                "non-finite special-power timer for player {}", player.id
            )));
        }
    }
    Ok(())
}

/// Stable, exact identity of an offline player selection. `template_index` is
/// signed because the C++ PlayerTemplate store is indexed by an `int`.
/// Restoration must validate the name/index pair and never resolve Random.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerTemplateBindingSnapshot {
    pub player_id: u32,
    pub template_name: String,
    pub template_index: i32,
}

/// C++ `Player::xfer` rank/skill/science purchase points
/// (`Player.cpp` 4268-4275: `m_rankLevel` / `m_skillPoints` / `m_sciencePurchasePoints`).
/// Kept as a world tail so historical nested `PlayerSnapshot` records stay aligned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerRankSnapshot {
    pub player_id: u32,
    pub rank_level: u32,
    pub skill_points: i32,
    pub science_purchase_points: i32,
}

/// C++ `Energy::xfer` v3 (`Energy.cpp:258-262`) `m_powerSabotagedTillFrame`.
/// World tail so nested `PlayerSnapshot` records stay aligned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerEnergySnapshot {
    pub player_id: u32,
    pub power_sabotaged_till_frame: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PopulationInfo {
    pub current: u32,
    pub maximum: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TechTreeSnapshot {
    pub unlocked_units: Vec<String>,
    pub unlocked_buildings: Vec<String>,
    pub unlocked_upgrades: Vec<String>,
    pub research_progress: BTreeMap<String, f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerStatisticsSnapshot {
    pub units_built: u32,
    pub units_lost: u32,
    pub buildings_built: u32,
    pub buildings_lost: u32,
    pub damage_dealt: f32,
    pub damage_received: f32,
    pub resources_gathered: u32,
    pub experience_gained: f32,
}

/// Team snapshot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamSnapshot {
    pub team: Team,
    pub players: Vec<u32>,
    pub allied_teams: Vec<Team>,
    pub is_defeated: bool,
    pub shared_vision: bool,
    pub shared_control: bool,
}
