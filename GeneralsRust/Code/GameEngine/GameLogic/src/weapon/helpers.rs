//! Shared leftover helpers extracted from weapon/mod.rs.

use super::masks_enums::{WeaponBonusConditionFlags, WeaponBonusConditionType, WeaponSlotType};

/// Wave 265: host-only path has no dual-world factory objects.
#[inline]
pub(crate) fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

pub use generals_sim::weapon::NO_MAX_SHOTS_LIMIT;
pub(crate) const EFFECTIVELY_UNLIMITED_CLIP_AMMO: u32 = 0x7fffffff;

/// Object ID type
pub type ObjectId = u32;
pub const INVALID_OBJECT_ID: ObjectId = 0;

pub(crate) fn ammo_count_for_clip_size(clip_size: i32) -> u32 {
    if clip_size <= 0 {
        EFFECTIVELY_UNLIMITED_CLIP_AMMO
    } else {
        clip_size as u32
    }
}

pub(crate) fn map_weapon_slot_to_common(slot: WeaponSlotType) -> crate::common::WeaponSlotType {
    slot.into()
}

pub(crate) fn map_common_bonus_flags(
    flags: crate::common::types::WeaponBonusConditionFlags,
) -> WeaponBonusConditionFlags {
    let mut mapped = WeaponBonusConditionFlags::new();

    if flags.contains(crate::common::types::WeaponBonusConditionFlags::GARRISONED) {
        mapped.set(WeaponBonusConditionType::Garrisoned);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::HORDE) {
        mapped.set(WeaponBonusConditionType::Horde);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::CONTINUOUS_FIRE_MEAN) {
        mapped.set(WeaponBonusConditionType::ContinuousFireMean);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::CONTINUOUS_FIRE_FAST) {
        mapped.set(WeaponBonusConditionType::ContinuousFireFast);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::NATIONALISM) {
        mapped.set(WeaponBonusConditionType::Nationalism);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::PLAYER_UPGRADE) {
        mapped.set(WeaponBonusConditionType::PlayerUpgrade);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::DRONE_SPOTTING) {
        mapped.set(WeaponBonusConditionType::DroneSpotting);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::DEMORALIZED) {
        mapped.set(WeaponBonusConditionType::Demoralized);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::ENTHUSIASTIC) {
        mapped.set(WeaponBonusConditionType::Enthusiastic);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::VETERAN) {
        mapped.set(WeaponBonusConditionType::Veteran);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::ELITE) {
        mapped.set(WeaponBonusConditionType::Elite);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::HERO) {
        mapped.set(WeaponBonusConditionType::Hero);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::BATTLEPLAN_BOMBARDMENT) {
        mapped.set(WeaponBonusConditionType::BattleplanBombardment);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::BATTLEPLAN_HOLDTHELINE) {
        mapped.set(WeaponBonusConditionType::BattleplanHoldtheLine);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::BATTLEPLAN_SEARCHANDDESTROY)
    {
        mapped.set(WeaponBonusConditionType::BattleplanSearchAndDestroy);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::SUBLIMINAL) {
        mapped.set(WeaponBonusConditionType::Subliminal);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::SOLO_HUMAN_EASY) {
        mapped.set(WeaponBonusConditionType::SoloHumanEasy);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::SOLO_HUMAN_NORMAL) {
        mapped.set(WeaponBonusConditionType::SoloHumanNormal);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::SOLO_HUMAN_HARD) {
        mapped.set(WeaponBonusConditionType::SoloHumanHard);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::SOLO_AI_EASY) {
        mapped.set(WeaponBonusConditionType::SoloAiEasy);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::SOLO_AI_NORMAL) {
        mapped.set(WeaponBonusConditionType::SoloAiNormal);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::SOLO_AI_HARD) {
        mapped.set(WeaponBonusConditionType::SoloAiHard);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::TARGET_FAERIE_FIRE) {
        mapped.set(WeaponBonusConditionType::TargetFaerieFire);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::FANATICISM) {
        mapped.set(WeaponBonusConditionType::Fanaticism);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::FRENZY_ONE) {
        mapped.set(WeaponBonusConditionType::FrenzyOne);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::FRENZY_TWO) {
        mapped.set(WeaponBonusConditionType::FrenzyTwo);
    }
    if flags.contains(crate::common::types::WeaponBonusConditionFlags::FRENZY_THREE) {
        mapped.set(WeaponBonusConditionType::FrenzyThree);
    }

    mapped
}
