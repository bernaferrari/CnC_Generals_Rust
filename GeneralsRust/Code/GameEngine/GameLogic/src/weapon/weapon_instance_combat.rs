//! Minimal no-op stubs for `Weapon` combat/firing/FX helpers.

use std::sync::{Arc, RwLock};

use crate::common::Coord3D;

use super::helpers::ObjectId;
use super::masks_enums::{WeaponBonus, WeaponError};
use super::weapon_instance::Weapon;

/// Source values read once at the firing boundary, before draw callbacks.
pub(crate) struct SourceFireFx {
    pub veterancy: crate::common::VeterancyLevel,
    pub stealth_suppressed: bool,
    pub drawable: Option<Arc<RwLock<crate::object::drawable::Drawable>>>,
    pub pose: Option<crate::object::draw::draw_module::WeaponFireFxSource>,
}

impl Weapon {
    pub(crate) fn deal_damage_internal(
        &mut self,
        _source_obj_id: ObjectId,
        _target_obj_id: Option<ObjectId>,
        _impact_pos: &Coord3D,
        _bonus: &WeaponBonus,
        _is_projectile_detonation: bool,
    ) -> Result<u32, WeaponError> {
        Ok(0)
    }

    pub(crate) fn fire_weapon_effects(
        &self,
        _source_obj_id: ObjectId,
        _source_pos: &Coord3D,
        _impact_pos: &Coord3D,
        _is_projectile_detonation: bool,
        _bonus: &WeaponBonus,
        _borrowed_source: Option<&crate::object::Object>,
    ) -> Result<(), WeaponError> {
        Ok(())
    }

    pub(crate) fn source_fire_fx(
        &self,
        _source_obj_id: ObjectId,
        _borrowed_source: Option<&crate::object::Object>,
    ) -> SourceFireFx {
        SourceFireFx {
            veterancy: crate::common::VeterancyLevel::Regular,
            stealth_suppressed: false,
            drawable: None,
            pose: None,
        }
    }
}
