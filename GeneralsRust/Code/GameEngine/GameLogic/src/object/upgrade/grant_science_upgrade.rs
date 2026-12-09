use crate::common::{ObjectID, UpgradeMaskType};
use crate::modules::UpgradeModuleInterface;
use crate::object::registry::OBJECT_REGISTRY;
use crate::object::upgrade::upgrade_module::{
    mux_can_upgrade, mux_give_self_upgrade_for_object,
};
use game_engine::common::rts::{SCIENCE_INVALID, ScienceType, get_science_store};
use game_engine::common::system::{Snapshotable, Xfer};
pub use game_engine::common::system::upgrade::GrantScienceUpgradeModuleData;
use game_engine::common::thing::module::{Module, NameKeyType};

/// Wave 448: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

/// Upgrade module that grants a science to the owning player.
pub struct GrantScienceUpgrade {
    module_name_key: NameKeyType,
    data: game_engine::common::thing::module::ModuleDataHandle,
    object_id: ObjectID,
    science_type: ScienceType,
    applied: bool,
}

impl GrantScienceUpgrade {
    pub fn new(
        module_name_key: NameKeyType,
        data: game_engine::common::thing::module::ModuleDataHandle,
        object_id: ObjectID,
    ) -> Self {
        Self {
            module_name_key,
            data,
            object_id,
            science_type: SCIENCE_INVALID,
            applied: false,
        }
    }

    fn resolve_science_type(&mut self) {
        let Some(store) = get_science_store() else {
            log::warn!("GrantScienceUpgrade: Science store not initialized");
            return;
        };
        self.science_type =
            store.get_science_from_internal_name(self.data.read().as_any().downcast_ref::<GrantScienceUpgradeModuleData>().expect("GrantScienceUpgradeModuleData").grant_science_name().as_str());
        if self.science_type == SCIENCE_INVALID {
            log::warn!(
                "GrantScienceUpgrade: Unknown science '{}'",
                self.data.read().as_any().downcast_ref::<GrantScienceUpgradeModuleData>().expect("GrantScienceUpgradeModuleData").grant_science_name()
            );
        }
    }
}

impl Module for GrantScienceUpgrade {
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

impl Snapshotable for GrantScienceUpgrade {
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

impl UpgradeModuleInterface for GrantScienceUpgrade {
    fn can_upgrade(&mut self, upgrade_mask: UpgradeMaskType) -> bool {
        mux_can_upgrade(&self.data.read().as_any().downcast_ref::<GrantScienceUpgradeModuleData>().expect("GrantScienceUpgradeModuleData").upgrade_mux_data, self.applied, upgrade_mask)
    }

    fn apply_upgrade(&mut self, _upgrade_mask: UpgradeMaskType) -> bool {
        // Wave 448: empty dual-world → false.
        if dual_world_registry_unavailable() {
            return false;
        }

        if self.applied {
            return false;
        }
        { let data = self.data.read().as_any().downcast_ref::<GrantScienceUpgradeModuleData>().expect("GrantScienceUpgradeModuleData").upgrade_mux_data.clone(); mux_give_self_upgrade_for_object(&data, self.object_id) };
        self.resolve_science_type();
        if self.science_type == SCIENCE_INVALID {
            // C++ still considers the upgrade executed even if the science name is invalid.
            self.applied = true;
            return true;
        }

        let science = self.science_type;
        if OBJECT_REGISTRY
            .with_object(self.object_id, |object_guard| {
                object_guard.with_controlling_player_mut(|player_guard| {
                    player_guard.grant_science(science);
                });
            })
            .is_none()
        {
            log::warn!("GrantScienceUpgrade: Object {} not found", self.object_id);
            self.applied = true;
            return true;
        }

        // C++ marks upgrade executed even if player is missing; keep parity.
        self.applied = true;
        true
    }

    fn remove_upgrade(&mut self, upgrade_mask: UpgradeMaskType) {
        // C++ does not remove granted science; resetUpgrade only clears executed.
        let _ = crate::object::upgrade::upgrade_module::mux_reset_upgrade(
            &self.data.read().as_any().downcast_ref::<GrantScienceUpgradeModuleData>().expect("GrantScienceUpgradeModuleData").upgrade_mux_data,
            &mut self.applied,
            upgrade_mask,
        );
    }
}
