//! FireWeaponWhenDeadBehavior - Rust conversion of C++ FireWeaponWhenDeadBehavior
//!
//! Fires a weapon when the object dies.
//! Original C++: FireWeaponWhenDeadBehavior.cpp
//! Rust conversion: 2025
//!
//! FILE: FireWeaponWhenDeadBehavior.cpp lines 1-145

use crate::upgrade::modules::upgrade_mux::UpgradeMuxRuntime;
use crate::common::{AsciiString, ObjectID, ObjectStatusTypes, UpgradeMaskType};
use crate::damage::DamageInfo;
use crate::modules::{BehaviorModuleInterface, DieModuleInterface, UpgradeModuleInterface};
use crate::object::Object as GameObject;
use crate::object::die::DieMuxDataExt;
use crate::upgrade::{UpgradeMask, UpgradeMux};
use crate::weapon::with_weapon_store;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{Module, ModuleData as EngineModuleData, NameKeyType};
use std::sync::{Arc, RwLock, Weak};

pub use generals_sim::object::fire_weapon_when_dead_behavior::FireWeaponWhenDeadBehaviorModuleData;

/// FireWeaponWhenDeadBehavior - Fires weapon on death
/// Matches C++ FireWeaponWhenDeadBehavior.cpp lines 42-145
pub struct FireWeaponWhenDeadBehavior {
    object_id: ObjectID,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
    upgrade_mux: UpgradeMux,
}

impl FireWeaponWhenDeadBehavior {
    /// Creates new FireWeaponWhenDeadBehavior. Matches C++ lines 42-49
    pub fn new_with_module_data(
        object: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let guard = module_data.read();
        let data = guard.downcast_ref::<FireWeaponWhenDeadBehaviorModuleData>()
            .ok_or("Invalid module data for FireWeaponWhenDeadBehavior")?;
        let mut upgrade_mux = UpgradeMux::new_shared(
            game_engine::common::thing::module::ModuleDataView::new(module_data.clone(), |data| {
                &data.downcast_ref::<FireWeaponWhenDeadBehaviorModuleData>()
                    .expect("Invalid module data").upgrade_mux_data
            }),
        );
        if data.initially_active {
            if let Ok(mut obj_guard) = object.write() {
                data.upgrade_mux_data.perform_upgrade_fx(&mut obj_guard);
                data.upgrade_mux_data.process_upgrade_removal(&mut obj_guard);
            }
            upgrade_mux.set_upgrade_executed(true);
        }
        drop(guard);

        Ok(Self {
            object_id: object
                .read()
                .ok()
                .map(|g| g.get_id())
                .unwrap_or(crate::common::INVALID_ID),
            module_data,
            upgrade_mux,
        })
    }
}

impl DieModuleInterface for FireWeaponWhenDeadBehavior {
    /// Called when object dies. Matches C++ lines 60-95
    fn on_die(
        &mut self,
        damage_info: &DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let guard = self.module_data.read();
        let data = guard.downcast_ref::<FireWeaponWhenDeadBehaviorModuleData>().expect("Invalid module data");

        // Check if upgrade is active. Matches C++ lines 65-66
        if !self.upgrade_mux.is_already_upgraded() {
            return Ok(());
        }

        let object = match (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) {
            Some(obj) => obj,
            None => return Ok(()),
        };

        let obj_read = match object.read() {
            Ok(guard) => guard,
            Err(_) => return Ok(()),
        };

        // Check if die is applicable. Matches C++ lines 68-70
        if !data.die_mux_data.is_die_applicable(&*obj_read, damage_info) {
            return Ok(());
        }

        // Never apply until built (don't fire on construction cancel). Matches C++ lines 73-75
        if obj_read.test_status(ObjectStatusTypes::UnderConstruction) {
            return Ok(());
        }

        // Check upgrade conflicts. Matches C++ lines 78-88
        let (_, conflicting_mask) = self.get_upgrade_activation_masks();

        if obj_read.completed_upgrades().intersects(conflicting_mask) {
            return Ok(());
        }

        if obj_read
            .with_controlling_player(|player_guard| {
                player_guard
                    .get_completed_upgrade_mask()
                    .intersects(conflicting_mask)
            })
            .unwrap_or(false)
        {
            return Ok(());
        }

        // Fire death weapon. Matches C++ lines 90-94
        // C++: if (d->m_deathWeapon) {
        //        TheWeaponStore->createAndFireTempWeapon(d->m_deathWeapon, obj, obj->getPosition());
        //      }
        if let Some(death_weapon_name) = data.death_weapon.clone() {
            let obj_position = *obj_read.get_position();
            let obj_id = obj_read.get_id();
            drop(obj_read); // Release read lock before resolving and firing
            drop(guard);

            if let Some(death_weapon_tmpl) =
                with_weapon_store(|store| store.find_weapon_template(&death_weapon_name).cloned())
                    .ok()
                    .flatten()
            {
                // Fire the death weapon using weapon store singleton
                // Matches C++ line 93: TheWeaponStore->createAndFireTempWeapon(d->m_deathWeapon, obj, obj->getPosition());
                crate::weapon::WeaponStore::create_and_fire_temp_weapon(
                    &death_weapon_tmpl,
                    obj_id,
                    None,
                    Some(&obj_position),
                )
                .ok();
            }
        }

        Ok(())
    }
}

impl UpgradeModuleInterface for FireWeaponWhenDeadBehavior {
    fn can_upgrade(&mut self, _upgrade_mask: UpgradeMaskType) -> bool {
        let mask = UpgradeMask::from_bits_retain(_upgrade_mask.bits());
        self.upgrade_mux.test_upgrade_conditions(mask)
    }

    fn apply_upgrade(&mut self, _upgrade_mask: UpgradeMaskType) -> bool {
        let Some(object_arc) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) else {
            return false;
        };
        let Ok(mut obj_guard) = object_arc.write() else {
            return false;
        };
        let mask = UpgradeMask::from_bits_retain(_upgrade_mask.bits());
        self.upgrade_mux.attempt_upgrade(mask, &mut obj_guard)
    }

    fn remove_upgrade(&mut self, _upgrade_mask: UpgradeMaskType) {
        let mask = UpgradeMask::from_bits_retain(_upgrade_mask.bits());
        let _ = self.upgrade_mux.reset_upgrade(mask);
    }
}

impl FireWeaponWhenDeadBehavior {
    fn get_upgrade_activation_masks(&self) -> (UpgradeMaskType, UpgradeMaskType) {
        let mut mux = self.module_data.read().downcast_ref::<FireWeaponWhenDeadBehaviorModuleData>()
            .expect("Invalid module data").upgrade_mux_data.clone();
        let (activation, conflicting) = mux.get_upgrade_activation_masks();
        (
            UpgradeMaskType::from_bits_retain(activation.to_bits()),
            UpgradeMaskType::from_bits_retain(conflicting.to_bits()),
        )
    }
}

impl BehaviorModuleInterface for FireWeaponWhenDeadBehavior {
    fn get_module_name(&self) -> &'static str {
        "FireWeaponWhenDeadBehavior"
    }

    fn get_die(&mut self) -> Option<&mut dyn DieModuleInterface> {
        Some(self)
    }

    fn get_upgrade(&mut self) -> Option<&mut dyn UpgradeModuleInterface> {
        Some(self)
    }
}


/// Glue that exposes FireWeaponWhenDeadBehavior through the common Module trait.
pub struct FireWeaponWhenDeadBehaviorModule {
    behavior: FireWeaponWhenDeadBehavior,
    module_name_key: NameKeyType,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
}

impl FireWeaponWhenDeadBehaviorModule {
    pub fn new(
        behavior: FireWeaponWhenDeadBehavior,
        module_name: &AsciiString,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Self {
        let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
        Self {
            behavior,
            module_name_key,
            module_data,
        }
    }
}


impl Module for FireWeaponWhenDeadBehaviorModule {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
            game_engine::common::thing::module::ModuleDataRead::shared(&self.module_data)
        }
}

/// Factory for creating FireWeaponWhenDeadBehavior
pub struct FireWeaponWhenDeadBehaviorFactory;

impl FireWeaponWhenDeadBehaviorFactory {
    pub fn create_behavior(
        thing: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Box<dyn BehaviorModuleInterface>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Box::new(FireWeaponWhenDeadBehavior::new_with_module_data(
            thing,
            module_data,
        )?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_module_data_defaults() {
        let data = FireWeaponWhenDeadBehaviorModuleData::default();
        assert!(!data.initially_active);
        assert!(data.death_weapon.is_none());
    }

    /// C++ FireWeaponWhenDeadBehavior.cpp:45-47 / UpgradeMux TriggeredBy tokens.
    #[test]
    fn parse_triggered_by_and_conflicts_with_tokens() {
        let mut data = FireWeaponWhenDeadBehaviorModuleData::default();
        data.upgrade_mux_data.definition
            .trigger_upgrade_names
            .push(crate::common::AsciiString::from("Upgrade_HE"));
        data.upgrade_mux_data.definition
            .conflicting_upgrade_names
            .push(crate::common::AsciiString::from("Upgrade_Bio"));
        assert!(data.upgrade_mux_data.definition.is_triggered_by("Upgrade_HE"));
        assert!(
            data.upgrade_mux_data.definition
                .conflicting_upgrade_names
                .iter()
                .any(|n| n.as_str() == "Upgrade_Bio")
        );
    }
}
