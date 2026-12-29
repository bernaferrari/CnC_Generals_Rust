//! Host superweapon / upgrade-research snapshot records.

use crate::game_logic::HostUpgradeResearch;
pub use generals_sim::special_power_strikes::SpecialPowerStrikeRegistrySnapshot;
use serde::{Deserialize, Serialize};

/// Snapshot of [`HostUpgradeRegistry`] for save/load.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostUpgradeRegistrySnapshot {
    /// Next allocator id after restore.
    pub next_id: u32,
    /// All research records (queued / completed / cancelled), sorted by id on capture.
    pub entries: Vec<HostUpgradeResearch>,
}

impl Default for HostUpgradeRegistrySnapshot {
    fn default() -> Self {
        Self {
            next_id: 0,
            entries: Vec::new(),
        }
    }
}
