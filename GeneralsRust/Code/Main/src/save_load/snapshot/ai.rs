//! AI player / strategy / global-AI snapshot records.

use crate::game_logic::{ObjectId, Team};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// AI player snapshot
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AIPlayerSnapshot {
    pub player_id: u32,
    pub difficulty: String,
    pub personality: String,
    pub current_strategy: String,
    /// Host AI registration is separate from a player's team slot.  Preserve
    /// it so a manually-paused skirmish AI stays paused after a load.
    #[serde(default = "default_ai_player_active")]
    pub is_active: bool,
    /// The host AI rebuild and defense anchor.
    #[serde(default)]
    pub base_center: Option<glam::Vec3>,
    pub base_center_set: bool,
    #[serde(default)]
    pub base_radius: f32,
    #[serde(default)]
    pub activity_count: u64,
    pub strategic_state: AIStrategicStateSnapshot,
    pub tactical_state: AITacticalStateSnapshot,
    pub economic_state: AIEconomicStateSnapshot,
}

fn default_ai_player_active() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AIStrategicStateSnapshot {
    pub current_phase: String,
    pub objectives: Vec<AIObjective>,
    pub threat_assessment: ThreatAssessmentSnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AIObjective {
    pub objective_type: String,
    pub priority: f32,
    pub target_position: Option<glam::Vec3>,
    pub assigned_units: Vec<ObjectId>,
    pub completion_percentage: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreatAssessmentSnapshot {
    pub enemy_strengths: BTreeMap<Team, f32>,
    pub vulnerable_areas: Vec<glam::Vec3>,
    pub threat_level: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AITacticalStateSnapshot {
    pub unit_groups: Vec<AIUnitGroupSnapshot>,
    pub active_attacks: Vec<AIAttackSnapshot>,
    pub defensive_positions: Vec<glam::Vec3>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AIUnitGroupSnapshot {
    pub group_id: u32,
    pub units: Vec<ObjectId>,
    pub role: String,
    pub current_task: String,
    pub formation: String,
    pub target_position: Option<glam::Vec3>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AIAttackSnapshot {
    pub attack_id: u32,
    pub target_position: glam::Vec3,
    pub assigned_groups: Vec<u32>,
    pub attack_phase: String,
    pub start_time: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AIEconomicStateSnapshot {
    pub build_priorities: Vec<BuildPriority>,
    pub economic_focus: String,
    pub resource_allocation: ResourceAllocation,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuildPriority {
    pub template_name: String,
    pub priority: f32,
    pub desired_count: u32,
    pub current_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceAllocation {
    pub military_percentage: f32,
    pub economic_percentage: f32,
    pub defensive_percentage: f32,
}

/// Global AI state snapshot
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GlobalAIStateSnapshot {
    pub global_timers: BTreeMap<String, f32>,
    pub global_flags: BTreeMap<String, bool>,
    pub difficulty_modifiers: DifficultyModifiers,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DifficultyModifiers {
    pub ai_resource_bonus: f32,
    pub ai_damage_bonus: f32,
    pub ai_health_bonus: f32,
    pub ai_build_speed_bonus: f32,
}

impl Default for DifficultyModifiers {
    fn default() -> Self {
        Self {
            ai_resource_bonus: 1.0,
            ai_damage_bonus: 1.0,
            ai_health_bonus: 1.0,
            ai_build_speed_bonus: 1.0,
        }
    }
}
