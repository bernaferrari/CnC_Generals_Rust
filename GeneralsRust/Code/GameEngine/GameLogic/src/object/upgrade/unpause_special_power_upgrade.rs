use std::sync::Arc;

use crate::common::{AsciiString, ObjectID, UpgradeMaskType};
use crate::modules::UpgradeModuleInterface;
use crate::object::special_power_interface_cast::module_special_power_interface;
use crate::object::special_power_template::find_or_create_special_power_template;
use crate::object::upgrade::upgrade_module::{
    UpgradeMuxData, mux_can_upgrade, mux_give_self_upgrade_for_object,
};
use crate::object::{OBJECT_REGISTRY, SpecialPowerTemplate};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::{Snapshotable, Xfer};
use game_engine::common::thing::module::{Module, ModuleData, ModuleInterfaceType, NameKeyType};

/// Wave 448: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

/// Module data describing the unpause special power upgrade.
#[derive(Debug, Clone)]
pub struct UnpauseSpecialPowerUpgradeModuleData {
    module_tag_name_key: NameKeyType,
    pub upgrade_mux_data: UpgradeMuxData,
    special_power_template: Option<Arc<SpecialPowerTemplate>>,
}

impl Default for UnpauseSpecialPowerUpgradeModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            upgrade_mux_data: UpgradeMuxData::default(),
            special_power_template: None,
        }
    }
}

impl UnpauseSpecialPowerUpgradeModuleData {
    pub fn special_power_template(&self) -> Option<&Arc<SpecialPowerTemplate>> {
        self.special_power_template.as_ref()
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, UNPAUSE_SPECIAL_POWER_UPGRADE_FIELDS)
    }
}

crate::impl_legacy_module_data_with_key_field!(
    UnpauseSpecialPowerUpgradeModuleData,
    module_tag_name_key
);

impl Snapshotable for UnpauseSpecialPowerUpgradeModuleData {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 0;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 0;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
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

impl Snapshotable for UnpauseSpecialPowerUpgrade {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: u8 = 0;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        crate::object::upgrade::upgrade_module::xfer_upgrade_module_with_version(
            xfer,
            &mut self.applied,
            std::any::type_name::<Self>(),
        )
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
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

fn parse_special_power_template_field(
    _ini: &mut INI,
    data: &mut UnpauseSpecialPowerUpgradeModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    let name = AsciiString::from(tokens[0]);
    data.special_power_template =
        crate::object::special_power_template::special_power_template_from_ini(_ini, &name);
    Ok(())
}

crate::impl_upgrade_mux_field_parsers!(UnpauseSpecialPowerUpgradeModuleData);

const UNPAUSE_SPECIAL_POWER_UPGRADE_FIELDS: &[FieldParse<UnpauseSpecialPowerUpgradeModuleData>] =
    crate::upgrade_mux_field_table!(FieldParse {
        token: "SpecialPowerTemplate",
        parse: parse_special_power_template_field,
    },);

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
        upg_data.special_power_template = Some(Arc::clone(&target_template));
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
