//! Upgrade Effects System (minimal stub; unused externally).

use super::UpgradeMask;
use crate::common::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpgradeEffectType {
    WeaponChange,
    WeaponDamageBonus,
    WeaponRangeBonus,
    WeaponRateOfFireBonus,
    ArmorChange,
    ArmorBonus,
    MaxHealthBonus,
    SpeedBonus,
    TurnRateBonus,
    VisionBonus,
    AbilityUnlock,
    LocomotorChange,
    ModelChange,
    StealthEnable,
    RadarEnable,
    CostModifier,
    ExperienceScalar,
}

#[derive(Debug, Clone)]
pub struct UpgradeEffect {
    pub effect_type: UpgradeEffectType,
    pub trigger_mask: UpgradeMask,
    pub modifier: Real,
    pub parameter: Option<AsciiString>,
}

impl UpgradeEffect {
    pub fn weapon_damage_bonus(trigger_mask: UpgradeMask, multiplier: Real) -> Self {
        Self {
            effect_type: UpgradeEffectType::WeaponDamageBonus,
            trigger_mask,
            modifier: multiplier,
            parameter: None,
        }
    }

    pub fn armor_bonus(trigger_mask: UpgradeMask, bonus_percent: Real) -> Self {
        Self {
            effect_type: UpgradeEffectType::ArmorBonus,
            trigger_mask,
            modifier: bonus_percent,
            parameter: None,
        }
    }

    pub fn speed_bonus(trigger_mask: UpgradeMask, bonus_percent: Real) -> Self {
        Self {
            effect_type: UpgradeEffectType::SpeedBonus,
            trigger_mask,
            modifier: bonus_percent,
            parameter: None,
        }
    }

    pub fn should_apply(&self, _active_mask: UpgradeMask) -> bool {
        false
    }
}

#[derive(Default)]
pub struct UpgradeEffectRegistry;

impl UpgradeEffectRegistry {
    pub fn new() -> Self {
        Self
    }

    pub fn register_effect(&mut self, _object_id: ObjectID, _effect: UpgradeEffect) {}

    pub fn get_effects(&self, _object_id: ObjectID) -> Option<&[UpgradeEffect]> {
        None
    }

    pub fn get_active_effects(
        &self,
        _object_id: ObjectID,
        _active_mask: UpgradeMask,
    ) -> Vec<&UpgradeEffect> {
        Vec::new()
    }
}
