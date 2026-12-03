//! Resource, combat, experience, and pathfinding snapshot records.

use super::SerializableVec3;
use crate::game_logic::{GeometryInfo, ObjectId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Resource manager snapshot
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ResourceManagerSnapshot {
    pub supply_deposits: Vec<SupplyDepositSnapshot>,
    pub resource_zones: Vec<ResourceZoneSnapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SupplyDepositSnapshot {
    pub position: glam::Vec3,
    pub amount: u32,
    pub depletion_rate: f32,
    pub harvesters: Vec<ObjectId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceZoneSnapshot {
    pub bounds: GeometryInfo,
    pub resource_type: String,
    pub total_amount: u32,
    pub remaining_amount: u32,
}

/// Combat tracking snapshot
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CombatTrackerSnapshot {
    pub active_combats: Vec<ActiveCombatSnapshot>,
    pub recent_deaths: Vec<DeathEventSnapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveCombatSnapshot {
    pub attacker: ObjectId,
    pub target: ObjectId,
    pub start_time: f32,
    pub damage_dealt: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeathEventSnapshot {
    pub object_id: ObjectId,
    pub killer_id: Option<ObjectId>,
    pub death_time: f32,
    pub death_position: glam::Vec3,
}

/// Redundant experience summary retained in the Rust snapshot wire format.
/// `ObjectSnapshot::experience` is authoritative; these are not replayable grants.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ExperienceTrackerSnapshot {
    pub experience_events: Vec<ExperienceEventSnapshot>,
    pub veterancy_bonuses: BTreeMap<ObjectId, VeterancyBonuses>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExperienceEventSnapshot {
    pub object_id: ObjectId,
    pub experience_gained: f32,
    pub source: String,
    pub timestamp: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VeterancyBonuses {
    pub health_bonus: f32,
    pub damage_bonus: f32,
    pub accuracy_bonus: f32,
    pub range_bonus: f32,
}

/// Pathfinding cache snapshot
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PathfindingCacheSnapshot {
    pub cached_paths: BTreeMap<(SerializableVec3, SerializableVec3), Vec<SerializableVec3>>,
    pub cache_timestamps: BTreeMap<(SerializableVec3, SerializableVec3), f32>,
}
