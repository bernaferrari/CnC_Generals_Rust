//! Shared leftover helpers extracted from weapon/mod.rs.

use super::masks_enums::WeaponBonusConditionFlags;

/// Wave 265: host-only path has no dual-world factory objects.
#[inline]
pub(crate) fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

pub use generals_sim::weapon::NO_MAX_SHOTS_LIMIT;

/// Object ID type
pub type ObjectId = u32;
pub const INVALID_OBJECT_ID: ObjectId = 0;

pub(crate) fn map_common_bonus_flags(
    flags: crate::common::types::WeaponBonusConditionFlags,
) -> WeaponBonusConditionFlags {
    flags.simulation_flags()
}

#[test]
fn bonus_masks_preserve_each_named_condition_across_the_reserved_crc_bit() {
    use super::{WEAPON_BONUS_NAMES, WeaponBonusConditionType};
    use crate::common::types::WeaponBonusConditionFlags as ObjectFlags;

    for name in WEAPON_BONUS_NAMES {
        let condition = WeaponBonusConditionType::from_ini(name).unwrap();
        let object_mask = ObjectFlags::from_name(name).unwrap();
        assert_eq!(ObjectFlags::for_condition(condition), object_mask, "{name}");
        assert_eq!(
            map_common_bonus_flags(object_mask).bits(),
            1 << condition as u8,
            "{name}"
        );
    }
}
