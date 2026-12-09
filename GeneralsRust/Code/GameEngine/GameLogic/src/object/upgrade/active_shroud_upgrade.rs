use crate::common::{ObjectID, UpgradeMaskType};
use crate::modules::UpgradeModuleInterface;
use crate::object::registry::OBJECT_REGISTRY;
use crate::object::upgrade::upgrade_module::{
    mux_can_upgrade, mux_give_self_upgrade_for_object,
};
use game_engine::common::system::{Snapshotable, Xfer};
pub use game_engine::common::system::upgrade::ActiveShroudUpgradeModuleData;
use game_engine::common::thing::module::{Module, NameKeyType};

/// Wave 448: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

/// Upgrade module that enables or increases shroud clearing capability.
pub struct ActiveShroudUpgrade {
    module_name_key: NameKeyType,
    data: game_engine::common::thing::module::ModuleDataHandle,
    object_id: ObjectID,
    applied: bool,
}

impl ActiveShroudUpgrade {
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


    fn apply_shroud_upgrade(&mut self) -> Result<(), String> {
        // Wave 448: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }

        let range = self.data.read().as_any().downcast_ref::<ActiveShroudUpgradeModuleData>().expect("ActiveShroudUpgradeModuleData").new_shroud_range();
        let object_id = self.object_id;
        match OBJECT_REGISTRY.with_object_mut(self.object_id, |object| {
            object.set_shroud_range(range);
            object.handle_partition_cell_maintenance();
        }) {
            Some(()) => Ok(()),
            None => Err(format!(
                "ActiveShroudUpgrade could not find object {} in registry",
                object_id
            )),
        }
    }
}

impl Module for ActiveShroudUpgrade {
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

impl Snapshotable for ActiveShroudUpgrade {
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

impl UpgradeModuleInterface for ActiveShroudUpgrade {
    fn can_upgrade(&mut self, upgrade_mask: UpgradeMaskType) -> bool {
        mux_can_upgrade(&self.data.read().as_any().downcast_ref::<ActiveShroudUpgradeModuleData>().expect("ActiveShroudUpgradeModuleData").upgrade_mux_data, self.applied, upgrade_mask)
    }

    fn apply_upgrade(&mut self, _upgrade_mask: UpgradeMaskType) -> bool {
        if self.applied {
            return false;
        }
        { let data = self.data.read().as_any().downcast_ref::<ActiveShroudUpgradeModuleData>().expect("ActiveShroudUpgradeModuleData").upgrade_mux_data.clone(); mux_give_self_upgrade_for_object(&data, self.object_id) };
        if self.apply_shroud_upgrade().is_ok() {
            self.applied = true;
            true
        } else {
            false
        }
    }

    fn remove_upgrade(&mut self, upgrade_mask: UpgradeMaskType) {
        // C++ resetUpgrade: clear executed so RemovesUpgrades can re-arm.
        // Does not revert shroud range.
        let _ = crate::object::upgrade::upgrade_module::mux_reset_upgrade(
            &self.data.read().as_any().downcast_ref::<ActiveShroudUpgradeModuleData>().expect("ActiveShroudUpgradeModuleData").upgrade_mux_data,
            &mut self.applied,
            upgrade_mask,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::ini::INI;
    use game_engine::common::thing::module::ModuleData;

    #[test]
    fn new_shroud_range_uses_ini_real_parser() {
        let mut data = ActiveShroudUpgradeModuleData::default();
        let mut ini = INI::new();
        ini.with_inline_source("NewShroudRange = 275.5\nEnd\n", |ini| {
            data.parse_from_ini(ini)
        })
        .expect("real shroud range");

        assert_eq!(data.new_shroud_range(), 275.5);
    }

    #[test]
    fn active_shroud_upgrade_builds_from_typed_config() {
        let mut data = ActiveShroudUpgradeModuleData::default();
        ModuleData::set_module_tag_name_key(&mut data, 0xCAFE);
        data.set_new_shroud_range(300.0);

        let module = ActiveShroudUpgrade::new(
            0xBEEF,
            game_engine::common::thing::module::ModuleDataHandle::new(data),
            42,
        );

        assert_eq!(module.module_name_key, 0xBEEF);
        assert_eq!(module.object_id, 42);
        assert_eq!(
            module
                .data
                .read()
                .as_any()
                .downcast_ref::<ActiveShroudUpgradeModuleData>()
                .expect("ActiveShroudUpgradeModuleData")
                .new_shroud_range(),
            300.0
        );
        assert_eq!(module.get_module_tag_name_key(), 0xCAFE);
    }
}
