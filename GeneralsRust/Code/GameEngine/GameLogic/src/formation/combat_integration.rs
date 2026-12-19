//! Combat Integration
//!
//! Handles formation behavior during combat, including breaking,
//! maintaining, and reforming formations.

use super::FormationError;
use crate::common::{ObjectID, Real};
use std::collections::HashMap;

/// Combat behavior configuration
#[derive(Debug, Clone)]
pub struct CombatBehavior {
    /// Break formation on engagement
    pub break_on_engagement: bool,

    /// Maintain formation while attacking
    pub maintain_while_attacking: bool,

    /// Reform after combat delay (seconds)
    pub reform_after_combat_delay: Real,

    /// Maximum combat duration before forced reform (seconds)
    pub max_combat_duration: Real,

    /// Compress formation in combat
    pub compress_in_combat: bool,

    /// Compression factor
    pub combat_compression: Real,

    /// Scatter on heavy damage
    pub scatter_on_heavy_damage: bool,

    /// Heavy damage threshold (percentage)
    pub heavy_damage_threshold: Real,
}

impl Default for CombatBehavior {
    fn default() -> Self {
        Self {
            break_on_engagement: false,
            maintain_while_attacking: true,
            reform_after_combat_delay: 3.0,
            max_combat_duration: 30.0,
            compress_in_combat: true,
            combat_compression: 0.7,
            scatter_on_heavy_damage: true,
            heavy_damage_threshold: 0.5,
        }
    }
}

/// Formation tactics in combat
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormationTactics {
    /// Standard combat tactics
    Standard,
    /// Aggressive advance
    Aggressive,
    /// Defensive stance
    Defensive,
    /// Flanking maneuver
    Flanking,
    /// Kiting (hit and run)
    Kiting,
    /// Scatter and engage
    Scatter,
}

/// Unit combat status
#[derive(Debug, Clone)]
struct UnitCombatStatus {
    unit_id: ObjectID,
    in_combat: bool,
    health_percentage: Real,
    last_attacked_frame: u32,
    current_target: Option<ObjectID>,
}

/// Formation combat integration
pub struct FormationCombat {
    /// Combat behavior settings
    behavior: CombatBehavior,

    /// Unit combat status
    unit_status: HashMap<ObjectID, UnitCombatStatus>,

    /// Current frame
    current_frame: u32,

    /// Current tactics
    current_tactics: FormationTactics,
}

impl FormationCombat {
    /// Create new formation combat handler
    pub fn new(behavior: CombatBehavior) -> Self {
        Self {
            behavior,
            unit_status: HashMap::new(),
            current_frame: 0,
            current_tactics: FormationTactics::Standard,
        }
    }

    /// Add unit to combat tracking
    pub fn add_unit(&mut self, unit_id: ObjectID, health_percentage: Real) {
        self.unit_status.insert(
            unit_id,
            UnitCombatStatus {
                unit_id,
                in_combat: false,
                health_percentage,
                last_attacked_frame: 0,
                current_target: None,
            },
        );
    }

    /// Remove unit from combat tracking
    pub fn remove_unit(&mut self, unit_id: ObjectID) {
        self.unit_status.remove(&unit_id);
    }

    /// Update unit in combat
    pub fn update_unit_combat(
        &mut self,
        unit_id: ObjectID,
        in_combat: bool,
        health_percentage: Real,
        target: Option<ObjectID>,
    ) {
        if let Some(status) = self.unit_status.get_mut(&unit_id) {
            status.in_combat = in_combat;
            status.health_percentage = health_percentage;
            status.current_target = target;

            if in_combat {
                status.last_attacked_frame = self.current_frame;
            }
        }
    }

    /// Set tactics
    pub fn set_tactics(&mut self, tactics: FormationTactics) {
        self.current_tactics = tactics;
    }
}
