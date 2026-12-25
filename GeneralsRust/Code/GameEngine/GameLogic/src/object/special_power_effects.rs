// FILE: special_power_effects.rs
// Port of Special Power effects system
// Author: Rust Port
// Desc: Special power effect application (damage, spawning, buffs/debuffs)

use crate::common::Coord3D;
use crate::common::KindOf;
use crate::helpers::TheGameLogic;
use crate::object::special_power_module::ObjectId;
use crate::object::special_power_types::SpecialPowerType;
use crate::player::player_list;
use serde::{Deserialize, Serialize};

/// Damage type for special power effects
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DamageType {
    /// Explosive damage (reduced by armor)
    Explosive,
    /// Fire damage (damage over time)
    Fire,
    /// Radiation damage (ignores armor, affects over time)
    Radiation,
    /// EMP damage (disables electronics)
    Emp,
    /// Chemical/Anthrax damage
    Chemical,
    /// Direct damage (no reduction)
    Direct,
}

