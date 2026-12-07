//! Player snapshot records.

use crate::command_system::SpecialPowerType;
use crate::game_logic::{Resources, Team};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use game_engine::common::rts::academy_stats::AcademyStats;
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
    pub rank_level: u32,
    pub skill_points: i32,
    pub science_purchase_points: i32,
    pub power_sabotaged_till_frame: u32,
    pub upgrades: Vec<String>,
    pub research_queue: Vec<String>,

    pub statistics: PlayerStatisticsSnapshot,
    pub academy_stats: AcademyStats,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerStatisticsSnapshot {
    pub units_built: u32,
    pub units_lost: u32,
    pub buildings_built: u32,
    pub buildings_lost: u32,
    pub resources_gathered: u32,
}
