//! Fire Weapon Collision Module
//!
//! FILE: fire_weapon_collide.rs
//! Author: Converted from Graham Smallwood's C++ implementation, April 2002
//! Desc: Shoot something that collides with me every frame with my weapon

use super::*;
use crate::common::types::WeaponBonusConditionFlags;
use crate::helpers::TheGameLogic;
use crate::weapon::{Weapon, WeaponSlotType, with_weapon_store};
#[cfg(test)]
use game_engine::common::ini::INI;
use game_engine::common::thing::module::ModuleDataHandle;
use std::sync::Arc;

pub use generals_sim::object::collide_data::FireWeaponCollideModuleData;

// The module factory retains the authored data. FireWeaponCollide::xfer
// transfers runtime weapon state only, as in FireWeaponCollide.cpp:107–139.

/// Fire Weapon Collide Module
///
/// This module fires a weapon at anything that collides with the owning object.
/// It can be configured to fire once or repeatedly, and can have status requirements.
pub struct FireWeaponCollide {
    object_id: ObjectId,
    module_data: ModuleDataHandle,
    collide_weapon: Weapon,
    ever_fired: bool,
    version: u32,
}

impl FireWeaponCollide {
    /// Create a new FireWeaponCollide instance
    ///
    /// # Arguments
    /// * `object_id` - The ID of the object this module belongs to
    /// * `module_data` - Configuration data for the fire weapon collision behavior
    pub fn new(
        object_id: ObjectId,
        module_data: ModuleDataHandle,
    ) -> Result<Self, CollisionError> {
        let (override_name, template_name) = {
            let guard = module_data.read();
            let data = guard.as_any().downcast_ref::<FireWeaponCollideModuleData>()
                .expect("FireWeaponCollide requires FireWeaponCollideModuleData");
            (data.template_override.clone(), data.weapon.weapon_name.clone())
        };

        let weapon_template = if let Some(name) = override_name.or(template_name) {
            with_weapon_store(|store| {
                store
                    .find_weapon_template(&name)
                    .map(|template| Arc::clone(template))
            })
            .map_err(|err| {
                CollisionError::InvalidObject(format!(
                    "Failed to access weapon store for '{}': {err}",
                    name
                ))
            })?
            .ok_or_else(|| {
                CollisionError::InvalidObject(format!(
                    "Collide weapon template '{}' not found",
                    name
                ))
            })?
        } else {
            return Err(CollisionError::InvalidObject(
                "FireWeaponCollide requires a collide weapon template".to_string(),
            ));
        };

        let collide_weapon = with_weapon_store(|store| {
            store.allocate_new_weapon(&weapon_template, WeaponSlotType::Primary)
        })
        .map_err(|err| {
            CollisionError::InvalidObject(format!(
                "Failed to allocate collide weapon instance: {err}"
            ))
        })?;

        Ok(Self {
            object_id,
            module_data,
            collide_weapon,
            ever_fired: false,
            version: 1,
        })
    }

    /// Check if the weapon should fire based on status and configuration
    ///
    /// # Arguments
    /// * `owner` - The object that owns this collision module
    pub fn should_fire_weapon(&self, owner: &dyn GameObject) -> bool {
        use generals_sim::object::ObjectStatusMaskType;

        let status = ObjectStatusMaskType::from_bits_retain(owner.get_status_bits().0);
        let data = self.module_data.read();
        let data = data.as_any().downcast_ref::<FireWeaponCollideModuleData>()
            .expect("FireWeaponCollide requires FireWeaponCollideModuleData");
        data.weapon.gate.can_fire(status, self.ever_fired)
    }

    /// Get the current version of this module for serialization
    pub fn get_version(&self) -> u32 {
        self.version
    }
}


impl CollideModule for FireWeaponCollide {
    fn on_collide(
        &mut self,
        other: Option<&dyn GameObject>,
        _loc: &Coord3D,
        _normal: &Coord3D,
    ) -> Result<(), CollisionError> {
        // Don't shoot the ground
        let other_obj = match other {
            Some(obj) => obj,
            None => return Ok(()), // Collision with ground, do nothing
        };

        let Some(owner) = TheGameLogic::find_object_by_id(self.object_id) else {
            return Ok(());
        };

        // This will fire at the target every frame, because multiple objects could be
        // colliding and we want to hurt them all. Another solution would be to keep
        // a map of object IDs and delays for each individually.
        if self.should_fire_weapon(&owner) {
            let Ok(owner_guard) = owner.read() else {
                return Ok(());
            };
            let source_id = owner_guard.get_id();
            let source_bonus_flags = owner_guard.get_weapon_bonus_condition();
            let container_bonus_flags = owner_guard
                .get_contained_by()
                .and_then(TheGameLogic::find_object_by_id)
                .and_then(|container| {
                    container
                        .read()
                        .ok()
                        .map(|g| g.get_weapon_bonus_condition())
                });
            drop(owner_guard);
            self.collide_weapon.load_ammo_now(source_id).map_err(|e| {
                CollisionError::InvalidObject(format!("Failed to load ammo: {}", e))
            })?;

            self.collide_weapon
                .fire_weapon(
                    source_id,
                    other_obj.get_id(),
                    TheGameLogic::get_frame(),
                    source_bonus_flags,
                    container_bonus_flags,
                )
                .map_err(|e| {
                    CollisionError::InvalidObject(format!("Failed to fire weapon: {}", e))
                })?;
        }

        Ok(())
    }

    fn would_like_to_collide_with(&self, _other: &dyn GameObject) -> bool {
        // C++ FireWeaponCollide does not override base CollideModule behavior.
        // Keep default parity: this predicate remains false.
        false
    }
}

// Mock-based tests removed to avoid mocks in fidelity-critical code.

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct CountingCrcXfer {
        bytes: usize,
    }


    #[test]
    fn parser_preserves_cpp_fields() {
        let _lock = crate::test_sync::lock();

        let mut data = FireWeaponCollideModuleData::default();
        let mut ini = INI::new();
        ini.with_inline_source(
            "CollideWeapon = TestCollisionWeapon\n\
             FireOnce = yes\n\
             RequiredStatus = UNDER_CONSTRUCTION\n\
             ForbiddenStatus = DESTROYED\n\
             End\n",
            |ini| data.parse_from_ini(ini),
        )
        .expect("fire weapon collide ini parses");

        assert_eq!(
            data.weapon.weapon_name.as_deref(),
            Some("TestCollisionWeapon")
        );
        assert!(data.weapon.gate.fire_once);
        assert_eq!(
            data.weapon.gate.required_status,
            ObjectStatusMaskType::UNDER_CONSTRUCTION
        );
        assert_eq!(
            data.weapon.gate.forbidden_status,
            ObjectStatusMaskType::DESTROYED
        );
    }

    #[test]
    fn renaming_one_definition_clears_only_its_legacy_weapon_override() {
        let mut original = FireWeaponCollideModuleData::default();
        original.set_weapon_template_override("OwnerWeapon");
        let other = original.clone();

        original.set_weapon_template_name("ReplacementWeapon");
        assert!(original.template_override.is_none());
        assert_eq!(other.template_override.as_deref(), Some("OwnerWeapon"));
    }

}
