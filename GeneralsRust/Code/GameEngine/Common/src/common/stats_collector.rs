//! Game statistics collector for tracking gameplay and performance metrics.

use std::collections::HashMap;
use crate::common::clock::Instant;
use std::time::Duration;

/// Game statistic types
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum StatType {
    // Unit stats
    UnitsBuilt,
    UnitsDestroyed,
    UnitsLost,
    UnitsKilled,
    UnitsHealed,
    UnitsPromoted,

    // Building stats
    BuildingsConstructed,
    BuildingsDestroyed,
    BuildingsLost,
    BuildingsCaptured,

    // Economy stats
    ResourcesGathered,
    ResourcesSpent,
    SuppliesCollected,

    // Combat stats
    BattlesWon,
    BattlesLost,
    DamageDealt,
    DamageTaken,
    ShotsHired,
    ShotsHit,

    // Special abilities
    SpecialPowersUsed,
    UpgradesCompleted,

    // Multiplayer stats
    GamesPlayed,
    GamesWon,
    GamesLost,

    // Performance stats
    AverageFrameTime,
    PeakFrameTime,
    TotalGameTime,
}

/// Per-player statistics
#[derive(Debug, Clone)]
pub struct PlayerStats {
    pub player_id: u32,
    pub stats: HashMap<StatType, u64>,
}

impl PlayerStats {
    pub fn new(player_id: u32) -> Self {
        Self {
            player_id,
            stats: HashMap::new(),
        }
    }

    pub fn increment(&mut self, stat_type: StatType, amount: u64) {
        *self.stats.entry(stat_type).or_insert(0) += amount;
    }

    pub fn get(&self, stat_type: &StatType) -> u64 {
        self.stats.get(stat_type).copied().unwrap_or(0)
    }
}

/// Rolling average tracker for performance metrics
#[derive(Debug, Clone)]
pub struct RollingAverage {
    values: Vec<f64>,
    max_samples: usize,
    sum: f64,
}

impl RollingAverage {
    pub fn new(max_samples: usize) -> Self {
        Self {
            values: Vec::with_capacity(max_samples),
            max_samples,
            sum: 0.0,
        }
    }

    pub fn add(&mut self, value: f64) {
        if self.values.len() >= self.max_samples {
            let removed = self.values.remove(0);
            self.sum -= removed;
        }
        self.values.push(value);
        self.sum += value;
    }

    pub fn average(&self) -> f64 {
        if self.values.is_empty() {
            0.0
        } else {
            self.sum / self.values.len() as f64
        }
    }

    pub fn min(&self) -> f64 {
        self.values.iter().copied().fold(f64::INFINITY, f64::min)
    }

    pub fn max(&self) -> f64 {
        self.values
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max)
    }
}

