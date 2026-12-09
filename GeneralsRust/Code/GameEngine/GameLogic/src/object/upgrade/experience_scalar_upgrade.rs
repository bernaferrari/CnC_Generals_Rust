#[cfg(test)]
use std::sync::Arc;
#[cfg(test)]
use crate::common::Real;

use crate::common::{ObjectID, UpgradeMaskType};
use crate::object::upgrade::upgrade_module::{mux_can_upgrade, mux_reset_upgrade};
use game_engine::common::system::{Snapshotable, Xfer};
pub use game_engine::common::system::upgrade::ExperienceScalarUpgradeModuleData;
use game_engine::common::thing::module::{Module, ModuleDataHandle, ModuleDataView, NameKeyType};

/// Upgrade module that increases XP gain rate on the owning object.
pub struct ExperienceScalarUpgrade {
    module_name_key: NameKeyType,
    data: ModuleDataView<ExperienceScalarUpgradeModuleData>,
    applied: bool,
}

impl ExperienceScalarUpgrade {
    pub fn new(
        module_name_key: NameKeyType,
        data: ModuleDataHandle,
        _object_id: ObjectID,
    ) -> Self {
        Self {
            module_name_key,
            data: ModuleDataView::new(data, |data| (data as &dyn std::any::Any).downcast_ref::<ExperienceScalarUpgradeModuleData>().expect("expected experience scalar upgrade data")),
            applied: false,
        }
    }
}

impl Module for ExperienceScalarUpgrade {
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
        self.data.handle().read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(self.data.handle())
    }
}

impl Snapshotable for ExperienceScalarUpgrade {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        // C++ derived CRC delegates to the base; only UpgradeMux contributes bytes.
        crate::object::upgrade::upgrade_module::crc_upgrade_module_state(xfer, self.applied)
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

impl ExperienceScalarUpgrade {
    pub(crate) fn can_upgrade(&self, mask: UpgradeMaskType) -> bool {
        mux_can_upgrade(&self.data.read().upgrade_mux_data, self.applied, mask)
    }

    /// Release the installed module before synchronous FX, removals, and owner effects.
    pub(crate) fn prepare_upgrade(
        &self,
        mask: UpgradeMaskType,
    ) -> Option<ModuleDataView<ExperienceScalarUpgradeModuleData>> {
        self.can_upgrade(mask).then(|| self.data.clone())
    }

    pub(crate) fn remove_upgrade(&mut self, mask: UpgradeMaskType) {
        // C++ resetUpgrade only clears execution; it does not undo the added scalar.
        mux_reset_upgrade(&self.data.read().upgrade_mux_data, &mut self.applied, mask);
    }

    pub(crate) fn finish_upgrade(&mut self) {
        // C++ commits after upgradeImplementation even when no tracker exists.
        self.applied = true;
    }
}

pub(crate) fn apply_to_object(
    data: &ExperienceScalarUpgradeModuleData,
    owner: &mut crate::object::Object,
) {
    // ExperienceScalarUpgrade.cpp:59–66 adds to this owner's existing scalar.
    let _ = owner.with_experience_tracker_mut(|tracker| {
        tracker.set_experience_scalar(tracker.get_experience_scalar() + data.add_xp_scalar());
    });
}

#[cfg(test)]
#[path = "experience_scalar_upgrade/tests.rs"]
mod ownership_tests;
