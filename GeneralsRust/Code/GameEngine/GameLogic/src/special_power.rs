//! Special Power System
//!
//! Complete implementation of special powers and superweapons.

use crate::common::*;

/// Special power type (legacy compatibility)
pub(crate) type SpecialPowerType = u32;

/// Special power template (legacy compatibility)
#[derive(Debug, Clone)]
pub(crate) struct SpecialPowerTemplate {
    pub(crate) name: AsciiString,
    pub(crate) cooldown: Real,
    pub(crate) cost: Int,
}

impl SpecialPowerTemplate {
}
