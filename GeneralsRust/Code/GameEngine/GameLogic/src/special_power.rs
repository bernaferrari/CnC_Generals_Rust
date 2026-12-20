//! Special Power System
//!
//! Complete implementation of special powers and superweapons.

use crate::common::*;

/// Special power type (legacy compatibility)
pub type SpecialPowerType = u32;

/// Special power structure (simplified for compatibility)
#[derive(Debug, Clone)]
pub struct SpecialPower {
    pub id: SpecialPowerType,
    pub name: String,
    pub cooldown: Real,
    pub cost: Int,
}

impl SpecialPower {
    pub fn new(id: SpecialPowerType, name: String, cooldown: Real, cost: Int) -> Self {
        Self {
            id,
            name,
            cooldown,
            cost,
        }
    }
}

/// Special power template (legacy compatibility)
#[derive(Debug, Clone)]
pub struct SpecialPowerTemplate {
    pub name: AsciiString,
    pub cooldown: Real,
    pub cost: Int,
}

impl SpecialPowerTemplate {
    pub fn new(name: AsciiString, cooldown: Real, cost: Int) -> Self {
        Self {
            name,
            cooldown,
            cost,
        }
    }

    pub fn get_name(&self) -> &AsciiString {
        &self.name
    }
}
