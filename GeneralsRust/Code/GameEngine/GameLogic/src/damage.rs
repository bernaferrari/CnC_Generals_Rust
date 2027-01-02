//! Direct translation of the legacy damage system.
//!
//! Mirrors the original `Damage.h` / `Damage.cpp` definitions with full
//! behavior parity: types, enums, serialization, and helper functions.

use crate::common::{Bool, Coord3D, ObjectID, ObjectStatusTypes, Real, ThingTemplate};
pub(crate) use crate::common::PlayerMaskType;
pub(crate) use generals_sim::damage::DamageType;
pub(crate) use generals_sim::damage::DeathType;
pub(crate) use generals_sim::damage::is_health_damaging_damage;
use std::sync::Arc;

/// Inputs that describe the damage being applied (`DamageInfoInput`).
#[derive(Debug, Clone)]
pub(crate) struct DamageInfoInput {
    pub(crate) source_id: ObjectID,
    pub(crate) source_template: Option<Arc<dyn ThingTemplate>>,
    pub(crate) source_player_mask: PlayerMaskType,
    pub(crate) damage_type: DamageType,
    pub(crate) damage_status_type: ObjectStatusTypes,
    pub(crate) damage_fx_override: DamageType,
    pub(crate) death_type: DeathType,
    pub(crate) amount: Real,
    pub(crate) kill: Bool,
    pub(crate) shock_wave_vector: Coord3D,
    pub(crate) shock_wave_amount: Real,
    pub(crate) shock_wave_radius: Real,
    pub(crate) shock_wave_taper_off: Real,
}

impl Default for DamageInfoInput {
    fn default() -> Self {
        Self {
            source_id: crate::common::INVALID_ID,
            source_template: None,
            source_player_mask: PlayerMaskType::none(),
            damage_type: DamageType::Explosion,
            damage_status_type: ObjectStatusTypes::None,
            damage_fx_override: DamageType::Unresistable,
            death_type: DeathType::Normal,
            amount: 0.0,
            kill: false,
            shock_wave_vector: Coord3D::new(0.0, 0.0, 0.0),
            shock_wave_amount: 0.0,
            shock_wave_radius: 0.0,
            shock_wave_taper_off: 0.0,
        }
    }
}

/// Outputs populated once damage processing completes (`DamageInfoOutput`).
#[derive(Debug, Clone)]
pub(crate) struct DamageInfoOutput {
    pub(crate) actual_damage_dealt: Real,
    pub(crate) actual_damage_clipped: Real,
    pub(crate) no_effect: Bool,
    /// Whether this damage killed the target (set by Object::check_health_and_die)
    pub(crate) killed_target: Bool,
    /// Experience points awarded to attacker (set by Object::award_kill_experience)
    pub(crate) experience_awarded: Real,
}

impl Default for DamageInfoOutput {
    fn default() -> Self {
        Self {
            actual_damage_dealt: 0.0,
            actual_damage_clipped: 0.0,
            no_effect: false,
            killed_target: false,
            experience_awarded: 0.0,
        }
    }
}

/// Combined snapshot describing both the requested damage and the resolved results.
#[derive(Debug, Clone, Default)]
pub(crate) struct DamageInfo {
    pub(crate) input: DamageInfoInput,
    pub(crate) output: DamageInfoOutput,
    /// Compatibility field - direct access to amount (same as input.amount)
    pub(crate) amount: Real,
    /// Compatibility field - direct access to damage_type (same as input.damage_type)
    pub(crate) damage_type: DamageType,
    /// Compatibility field - direct access to death_type (same as input.death_type)
    pub(crate) death_type: DeathType,
    /// Compatibility field - direct access to source_id (same as input.source_id)
    pub(crate) source_id: ObjectID,
}

impl DamageInfo {

    /// Create a damage packet with the common parameters used across the codebase.
    pub(crate) fn with_simple(
        amount: Real,
        source_id: ObjectID,
        damage_type: DamageType,
        death_type: DeathType,
    ) -> Self {
        let mut info = Self::default();
        info.input.amount = amount;
        info.input.source_id = source_id;
        info.input.damage_type = damage_type;
        info.input.death_type = death_type;
        // Sync compatibility fields
        info.amount = amount;
        info.source_id = source_id;
        info.damage_type = damage_type;
        info.death_type = death_type;
        info
    }

    /// Synchronize compatibility fields from input
    pub(crate) fn sync_from_input(&mut self) {
        self.amount = self.input.amount;
        self.damage_type = self.input.damage_type;
        self.death_type = self.input.death_type;
        self.source_id = self.input.source_id;
    }
}
