// FILE: special_power_mask_type.rs
// Ported from: GeneralsMD/Code/GameEngine/Include/Common/SpecialPowerMaskType.h
// Author: JKMCD, Aug 2002

pub use crate::common::rts::special_power::SpecialPowerType;

/// SPECIALPOWER_COUNT from C++ SpecialPowerType.h
pub const SPECIALPOWER_COUNT: usize = 67;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpecialPowerMaskType {
    bits: u128,
}

impl SpecialPowerMaskType {
    pub const fn new() -> Self {
        Self { bits: 0 }
    }

    pub const fn from_power(power_index: usize) -> Self {
        if power_index < SPECIALPOWER_COUNT {
            Self {
                bits: 1u128 << power_index,
            }
        } else {
            Self::new()
        }
    }

    pub fn set(&mut self, power_index: usize) {
        if power_index < SPECIALPOWER_COUNT {
            self.bits |= 1u128 << power_index;
        }
    }

    pub fn clear(&mut self, power_index: usize) {
        if power_index < SPECIALPOWER_COUNT {
            self.bits &= !(1u128 << power_index);
        }
    }

    pub fn test(&self, power_index: usize) -> bool {
        if power_index < SPECIALPOWER_COUNT {
            (self.bits & (1u128 << power_index)) != 0
        } else {
            false
        }
    }

    pub fn union(&self, other: &Self) -> Self {
        Self {
            bits: self.bits | other.bits,
        }
    }

    pub fn intersection(&self, other: &Self) -> Self {
        Self {
            bits: self.bits & other.bits,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.bits == 0
    }

    pub fn clear_all(&mut self) {
        self.bits = 0;
    }
}

impl Default for SpecialPowerMaskType {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::{SPECIALPOWER_COUNT, SpecialPowerMaskType};

    #[test]
    fn valid_boundary_indices_round_trip() {
        for idx in [0, 1, 30, SPECIALPOWER_COUNT - 1] {
            let from_single = SpecialPowerMaskType::from_power(idx);
            assert!(from_single.test(idx));
            assert!(!from_single.is_empty());

            let mut mask = SpecialPowerMaskType::new();
            assert!(!mask.test(idx));
            mask.set(idx);
            assert!(mask.test(idx));
            assert_eq!(mask, from_single);
            mask.clear(idx);
            assert!(!mask.test(idx));
            assert!(mask.is_empty());
        }
    }

    #[test]
    fn out_of_bounds_indices_do_not_overflow_or_mutate() {
        let sentinel = SpecialPowerMaskType::from_power(SPECIALPOWER_COUNT - 1);
        for idx in [SPECIALPOWER_COUNT, 127, 128, usize::MAX] {
            assert!(SpecialPowerMaskType::from_power(idx).is_empty());
            assert!(!SpecialPowerMaskType::new().test(idx));

            let mut empty = SpecialPowerMaskType::new();
            empty.set(idx);
            assert!(empty.is_empty());

            let mut mask = sentinel;
            mask.set(idx);
            assert_eq!(mask, sentinel);
            assert!(!mask.test(idx));
            mask.clear(idx);
            assert_eq!(mask, sentinel);
        }
    }
}
