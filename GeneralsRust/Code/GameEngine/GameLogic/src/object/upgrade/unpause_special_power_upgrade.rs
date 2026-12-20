use std::sync::Arc;

use crate::common::{ObjectID, UpgradeMaskType};
use crate::modules::UpgradeModuleInterface;
use crate::object::special_power_interface_cast::module_special_power_interface;
use crate::object::special_power_module::SpecialPowerDataParseFromIni;
use crate::object::upgrade::upgrade_module::{
    mux_can_upgrade, mux_give_self_upgrade_for_object,
};
use crate::object::OBJECT_REGISTRY;
use game_engine::common::ini::{INI, INIError};
use game_engine::common::thing::module::{Module, ModuleInterfaceType, NameKeyType};

/// Wave 448: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

/// Module data describing the unpause special power upgrade (owned by `generals_sim`).
pub use generals_sim::object::unpause_special_power_upgrade::UnpauseSpecialPowerUpgradeModuleData;

/// Parses `UnpauseSpecialPowerUpgradeModuleData` using `GameLogic`'s canonical
/// `SpecialPowerStore` so `Arc<SpecialPowerTemplate>` pointer identity is preserved.
pub fn parse_unpause_special_power_upgrade_from_ini(
    data: &mut UnpauseSpecialPowerUpgradeModuleData,
    ini: &mut INI,
) -> Result<(), INIError> {
    data.parse_from_ini_with_loader(
        ini,
        crate::object::special_power_template::special_power_template_from_ini,
    )
}

impl SpecialPowerDataParseFromIni for UnpauseSpecialPowerUpgradeModuleData {
    fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        parse_unpause_special_power_upgrade_from_ini(self, ini)
    }
}


/// Upgrade module that enables/unpauses a special power on the owning object.
pub struct UnpauseSpecialPowerUpgrade {
    module_name_key: NameKeyType,
    data: game_engine::common::thing::module::ModuleDataHandle,
    object_id: ObjectID,
    applied: bool,
}

impl UnpauseSpecialPowerUpgrade {
    pub fn new(
        module_name_key: NameKeyType,
        data: game_engine::common::thing::module::ModuleDataHandle,
        object_id: ObjectID,
    ) -> Self {
        Self {
            module_name_key,
            data,
            object_id,
            applied: false,
        }
    }
}

impl Module for UnpauseSpecialPowerUpgrade {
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
        self.data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(&self.data)
    }
}


impl UpgradeModuleInterface for UnpauseSpecialPowerUpgrade {
    fn can_upgrade(&mut self, upgrade_mask: UpgradeMaskType) -> bool {
        mux_can_upgrade(&self.data.read().as_any().downcast_ref::<UnpauseSpecialPowerUpgradeModuleData>().expect("UnpauseSpecialPowerUpgradeModuleData").upgrade_mux_data, self.applied, upgrade_mask)
    }

    fn apply_upgrade(&mut self, _upgrade_mask: UpgradeMaskType) -> bool {
        // Wave 448: empty dual-world → false.
        if dual_world_registry_unavailable() {
            return false;
        }

        if self.applied {
            return false;
        }
        { let data = self.data.read().as_any().downcast_ref::<UnpauseSpecialPowerUpgradeModuleData>().expect("UnpauseSpecialPowerUpgradeModuleData").upgrade_mux_data.clone(); mux_give_self_upgrade_for_object(&data, self.object_id) };
        let expected_template = {
            let data = self.data.read();
            let data = data.as_any().downcast_ref::<UnpauseSpecialPowerUpgradeModuleData>().expect("UnpauseSpecialPowerUpgradeModuleData");
            let Some(template) = data.special_power_template() else {
                log::warn!(
                    "UnpauseSpecialPowerUpgrade: Missing SpecialPowerTemplate on object {}",
                    self.object_id
                );
                self.applied = true;
                return true;
            };
            Arc::clone(template)
        };
        let object_id = self.object_id;
        let Some(()) = OBJECT_REGISTRY.with_object_mut(self.object_id, |object_guard| {
            let mut paused = false;
            for module_handle in
                object_guard.modules_with_interface(ModuleInterfaceType::SPECIAL_POWER)
            {
                module_handle.with_module(|module| {
                    let Some(sp_module) = module_special_power_interface(module) else {
                        return;
                    };
                    // C++ UnpauseSpecialPowerUpgrade.cpp:66 compares SpecialPowerTemplate*
                    // pointer identity rather than template name strings.
                    if sp_module
                        .get_special_power_template_full()
                        .is_some_and(|template| Arc::ptr_eq(&template, &expected_template))
                    {
                        sp_module.pause_countdown(false);
                        paused = true;
                    }
                });
            }

            if !paused {
                for mut behavior in object_guard.get_behavior_modules() {
                    let mut behavior_guard = match behavior.access() {
                        Ok(guard) => guard,
                        Err(_) => {
                            log::warn!(
                                "UnpauseSpecialPowerUpgrade: Failed to lock behavior on object {}",
                                object_id
                            );
                            continue;
                        }
                    };

                    if let Some(sp_module) = behavior_guard.get_special_power_module_interface() {
                        if sp_module
                            .get_special_power_template_full()
                            .is_some_and(|template| Arc::ptr_eq(&template, &expected_template))
                        {
                            sp_module.pause_countdown(false);
                        }
                    }
                }
            }
        }) else {
            log::warn!(
                "UnpauseSpecialPowerUpgrade: Object {} not found",
                self.object_id
            );
            return false;
        };

        self.applied = true;
        true
    }

    fn remove_upgrade(&mut self, upgrade_mask: UpgradeMaskType) {
        // C++ does not revert this upgrade; resetUpgrade only clears executed.
        let _ = crate::object::upgrade::upgrade_module::mux_reset_upgrade(
            &self.data.read().as_any().downcast_ref::<UnpauseSpecialPowerUpgradeModuleData>().expect("UnpauseSpecialPowerUpgradeModuleData").upgrade_mux_data,
            &mut self.applied,
            upgrade_mask,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::Object;
    use crate::object::special_power_module::{SpecialPowerModule, SpecialPowerModuleData};
    use crate::object::special_power_template::SpecialPowerTemplate;
    use game_engine::common::thing::module::ModuleDataHandle;
    use std::sync::RwLock;

    #[test]
    fn unpause_matches_special_power_template_by_arc_identity_not_name() {
        let object_id = 987_654;
        let target_template = Arc::new(SpecialPowerTemplate::new(
            "SpecialPowerSharedName".to_string(),
            101,
        ));
        let imposter_template = Arc::new(SpecialPowerTemplate::new(
            "SpecialPowerSharedName".to_string(),
            102,
        ));
        assert!(!Arc::ptr_eq(&target_template, &imposter_template));

        let mut target_data = SpecialPowerModuleData::default();
        target_data.special_power_template = Some(Arc::clone(&target_template));
        target_data.starts_paused = true;
        let mut target_mod = SpecialPowerModule::new(object_id, target_data.clone());
        target_mod.pause_countdown(true);

        let mut imposter_data = SpecialPowerModuleData::default();
        imposter_data.special_power_template = Some(Arc::clone(&imposter_template));
        imposter_data.starts_paused = true;
        let mut imposter_mod = SpecialPowerModule::new(object_id, imposter_data.clone());
        imposter_mod.pause_countdown(true);

        let mut obj = Object::new_test(object_id, 100.0);
        obj.install_module_for_test(
            "SpecialPowerImposter",
            Box::new(imposter_mod),
            ModuleDataHandle::new(imposter_data),
            ModuleInterfaceType::SPECIAL_POWER,
        );
        obj.install_module_for_test(
            "SpecialPowerTarget",
            Box::new(target_mod),
            ModuleDataHandle::new(target_data),
            ModuleInterfaceType::SPECIAL_POWER,
        );
        let obj_arc = Arc::new(RwLock::new(obj));
        OBJECT_REGISTRY.register_object(object_id, &obj_arc);

        let mut upg_data = UnpauseSpecialPowerUpgradeModuleData::default();
        upg_data.set_special_power_template(Some(Arc::clone(&target_template)));
        let mut upgrade = UnpauseSpecialPowerUpgrade::new(
            1,
            ModuleDataHandle::new(upg_data),
            object_id,
        );
        assert!(upgrade.apply_upgrade(UpgradeMaskType::from_bits_truncate(1)));

        let mut target_ready = None;
        let mut imposter_ready = None;
        OBJECT_REGISTRY.with_object_mut(object_id, |obj| {
            for handle in obj.modules_with_interface(ModuleInterfaceType::SPECIAL_POWER) {
                handle.with_module(|module| {
                    let sp = module
                        .as_any()
                        .downcast_ref::<SpecialPowerModule>()
                        .expect("SpecialPowerModule");
                    let tmpl = sp.get_special_power_template_full().unwrap();
                    if Arc::ptr_eq(&tmpl, &target_template) {
                        target_ready = Some(sp.is_ready());
                    } else if Arc::ptr_eq(&tmpl, &imposter_template) {
                        imposter_ready = Some(sp.is_ready());
                    }
                });
            }
        });

        OBJECT_REGISTRY.unregister_object(object_id);

        assert_eq!(
            target_ready,
            Some(true),
            "module sharing the exact Arc<SpecialPowerTemplate> must be unpaused"
        );
        assert_eq!(
            imposter_ready,
            Some(false),
            "distinct SpecialPowerTemplate with the same name must remain paused"
        );
    }
}
