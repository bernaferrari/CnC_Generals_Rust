// FILE: special_power_mask_type.rs
// Ported from: GeneralsMD/Code/GameEngine/Include/Common/SpecialPowerMaskType.h
// Author: JKMCD, Aug 2002

pub use crate::common::rts::special_power::SpecialPowerType;

/// SPECIALPOWER_COUNT from C++ SpecialPowerType.h
pub const SPECIALPOWER_COUNT: usize = 67;

#[cfg(test)]
mod tests {
    use super::{SPECIALPOWER_COUNT, };
}
