//! Upgrade Mux System
//!
//! Base functionality for modules that respond to upgrade triggers.
//! Matches C++ UpgradeMux and UpgradeMuxData from UpgradeModule.h/.cpp
//!
//! Original C++ Authors: Johnson, Day, Smallwood, September 2002

use super::super::{UpgradeMask, upgrade_mask_for_name};

/// C++ Module.cpp:277-282 / 291-296 — unknown nonempty non-None names throw INI_INVALID_DATA.
fn resolve_named_upgrade_mask(name: &str) -> UpgradeMask {
    if name.is_empty() || name.eq_ignore_ascii_case("None") {
        return UpgradeMask::none();
    }
    let center = super::super::center::get_upgrade_center();
    let center = crate::read_or_recover(&center);
    match center.mask_for_name(name) {
        Some(mask) => mask,
        None => panic!(
            "An upgrade module references {name}, which is not an Upgrade (C++ INI_INVALID_DATA)"
        ),
    }
}

use crate::common::*;
pub use game_engine::common::system::upgrade::UpgradeMuxData;

use game_engine::common::thing::module::{ModuleData, ModuleDataHandle, ModuleDataView};
use generals_sim::upgrade::UpgradeConditions;

pub(super) trait UpgradeDefinition: ModuleData {
    fn mux(&self) -> &UpgradeMuxData;
}

/// Validate once before building both views. An override writes through the
/// same handle, so the module and its activation masks see the same changes.
pub(super) fn checked_definition<T: UpgradeDefinition>(
    handle: ModuleDataHandle,
) -> Result<(ModuleDataView<T>, UpgradeMux), String> {
    if !handle.is::<T>() {
        return Err(format!(
            "Expected upgrade data {}",
            std::any::type_name::<T>()
        ));
    }

    fn project<T: UpgradeDefinition>(data: &dyn ModuleData) -> &T {
        let any: &dyn std::any::Any = data;
        let Some(typed) = any.downcast_ref::<T>() else {
            unreachable!("ModuleDataHandle writes preserve the validated concrete type");
        };
        typed
    }

    let data = ModuleDataView::new(handle.clone(), project::<T>);
    let mux = ModuleDataView::new(handle, |data| project::<T>(data).mux());
    Ok((data, UpgradeMux::new_shared(mux)))
}

/// Interface for upgrade modules
/// Matches C++ UpgradeModuleInterface from UpgradeModule.h
pub trait UpgradeModuleInterface {
    fn is_already_upgraded(&self) -> bool;
    fn attempt_upgrade(&mut self, key_mask: UpgradeMask, object: &mut Object) -> bool;
    fn would_upgrade(&self, key_mask: UpgradeMask) -> bool;
    fn reset_upgrade(&mut self, key_mask: UpgradeMask) -> bool;
    fn test_upgrade_conditions(&self, key_mask: UpgradeMask) -> bool;
    fn force_refresh_upgrade(&mut self, object: &mut Object);
}

/// Resolve upgrade masks and dispatch effects through the legacy runtime.
pub trait UpgradeMuxRuntime {
    fn get_upgrade_activation_masks(&mut self) -> (UpgradeMask, UpgradeMask);
    fn perform_upgrade_fx(&self, object: &mut Object);
    fn process_upgrade_removal(&self, object: &mut Object);
}

impl UpgradeMuxRuntime for UpgradeMuxData {
    fn get_upgrade_activation_masks(&mut self) -> (UpgradeMask, UpgradeMask) {
        self.cache_activation_masks_with(resolve_named_upgrade_mask)
    }

    fn perform_upgrade_fx(&self, object: &mut Object) {
        if let Some(fx_name) = &self.definition.fx_list_name {
            if let Some(fx_mgr) = crate::helpers::get_fx_list_manager() {
                fx_mgr.do_fx_for_object(
                    NameKeyGenerator::name_to_key(fx_name.as_str()) as FXListId,
                    object,
                );
            } else {
                log::debug!(
                    "Upgrade FX list requested for object {}, but FX manager is not registered",
                    object.get_id()
                );
            }
        }
    }

    fn process_upgrade_removal(&self, object: &mut Object) {
        for name in &self.definition.removal_upgrade_names {
            let mask = upgrade_mask_for_name(name.as_str());
            let mask_bits = crate::common::UpgradeMaskType::from_bits_retain(mask.to_bits());
            object.remove_upgrade_mask(mask_bits);
            log::debug!(
                "Removed conflicting upgrade {} (mask {:?}) from object {}",
                name,
                mask,
                object.get_id()
            );
        }
    }
}

enum UpgradeMuxDataRead<'a> {
    Borrowed(&'a UpgradeMuxData),
    Shared(parking_lot::MappedRwLockReadGuard<'a, UpgradeMuxData>),
}

impl std::ops::Deref for UpgradeMuxDataRead<'_> {
    type Target = UpgradeMuxData;

    fn deref(&self) -> &Self::Target {
        match self {
            Self::Borrowed(data) => data,
            Self::Shared(data) => data,
        }
    }
}

/// Upgrade mux state and behavior
/// Matches C++ UpgradeMux from UpgradeModule.h/.cpp
#[derive(Debug)]
pub struct UpgradeMux {
    pub data: UpgradeMuxData,
    shared_data: Option<ModuleDataView<UpgradeMuxData>>,
    upgrade_executed: bool,
}

impl UpgradeMux {
    pub fn new(data: UpgradeMuxData) -> Self {
        Self {
            data,
            shared_data: None,
            upgrade_executed: false,
        }
    }

    pub fn new_shared(data: ModuleDataView<UpgradeMuxData>) -> Self {
        Self {
            data: UpgradeMuxData::default(),
            shared_data: Some(data),
            upgrade_executed: false,
        }
    }

    pub fn data_snapshot(&self) -> UpgradeMuxData {
        match &self.shared_data {
            Some(data) => data.read().clone(),
            None => self.data.clone(),
        }
    }

    fn current_data(&self) -> UpgradeMuxDataRead<'_> {
        match &self.shared_data {
            Some(data) => UpgradeMuxDataRead::Shared(data.read()),
            None => UpgradeMuxDataRead::Borrowed(&self.data),
        }
    }

    pub(crate) fn is_triggered_by(&self, upgrade: &str) -> bool {
        self.current_data().definition.is_triggered_by(upgrade)
    }

    pub(crate) fn activation_masks(&self) -> (UpgradeMask, UpgradeMask) {
        self.current_data()
            .activation_masks_with(resolve_named_upgrade_mask)
    }

    pub fn is_already_upgraded(&self) -> bool {
        self.upgrade_executed
    }

    pub fn set_upgrade_executed(&mut self, executed: bool) {
        self.upgrade_executed = executed;
    }

    pub fn attempt_upgrade(&mut self, key_mask: UpgradeMask, object: &mut Object) -> bool {
        self.attempt_upgrade_with(key_mask, object, |_, _| {})
    }

    /// UpgradeModule.cpp:140-146 removes conflicting upgrades before applying
    /// this module's effect. Only the completed upgrade is marked executed.
    pub(super) fn attempt_upgrade_with(
        &mut self,
        key_mask: UpgradeMask,
        object: &mut Object,
        apply: impl FnOnce(&Self, &mut Object),
    ) -> bool {
        if !self.would_upgrade(key_mask) {
            return false;
        }
        let data = self.data_snapshot();
        data.perform_upgrade_fx(object);
        data.process_upgrade_removal(object);
        apply(self, object);
        self.set_upgrade_executed(true);
        true
    }

    pub fn would_upgrade(&self, key_mask: UpgradeMask) -> bool {
        let conditions = self.current_conditions();
        !self.upgrade_executed && conditions.can_trigger(key_mask.bits())
    }

    pub fn test_upgrade_conditions(&self, key_mask: UpgradeMask) -> bool {
        self.current_conditions().is_satisfied(key_mask.bits())
    }

    fn current_conditions(&self) -> UpgradeConditions {
        let data = self.current_data();
        let (activation, conflicts) = data.activation_masks_with(resolve_named_upgrade_mask);
        UpgradeConditions {
            activation: activation.bits(),
            conflicts: conflicts.bits(),
            requires_all_triggers: data.definition.requires_all_triggers,
        }
    }

    pub fn reset_upgrade(&mut self, key_mask: UpgradeMask) -> bool {
        let (activation, _) = self
            .current_data()
            .activation_masks_with(resolve_named_upgrade_mask);

        if key_mask.test_for_any(activation) && self.upgrade_executed {
            self.upgrade_executed = false;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrade_effect_runs_before_completion_and_applies_once_until_reset() {
        let key = UpgradeMask::from_bits_retain(1);
        let mut data = UpgradeMuxData::default();
        data.definition
            .parse_triggered_by_tokens(&["Trigger"])
            .unwrap();
        data.cache_activation_masks_with(|_| key);
        let mut mux = UpgradeMux::new(data);
        let mut object = Object::new_test(1, 100.0);
        let mut applications = 0;
        let mut apply = |mux: &UpgradeMux, _: &mut Object| {
            assert!(!mux.is_already_upgraded());
            applications += 1;
        };
        assert!(!mux.attempt_upgrade_with(UpgradeMask::none(), &mut object, &mut apply));
        assert!(mux.attempt_upgrade_with(key, &mut object, &mut apply));
        assert!(mux.is_already_upgraded());
        assert!(!mux.attempt_upgrade_with(key, &mut object, &mut apply));
        assert!(mux.reset_upgrade(key));
        assert!(mux.attempt_upgrade_with(key, &mut object, &mut apply));
        assert_eq!(applications, 2);
    }
}

#[cfg(test)]
mod definition_tests {
    use super::*;
    use generals_sim::object::upgrade_module_data::{
        ArmorUpgradeModuleData, WeaponSetUpgradeModuleData,
    };

    #[test]
    fn checked_views_reject_wrong_types_and_follow_live_overrides() {
        let handle = ModuleDataHandle::new(ArmorUpgradeModuleData::default());
        assert!(checked_definition::<WeaponSetUpgradeModuleData>(handle.clone()).is_err());
        let (data, mux) = checked_definition::<ArmorUpgradeModuleData>(handle.clone()).unwrap();
        let before = mux.data_snapshot().definition.requires_all_triggers;
        {
            let mut guard = handle.write();
            let any: &mut dyn std::any::Any = &mut *guard;
            any.downcast_mut::<ArmorUpgradeModuleData>()
                .unwrap()
                .upgrade_mux_data
                .definition
                .requires_all_triggers = !before;
        }
        assert_eq!(data.read().mux().definition.requires_all_triggers, !before);
        assert_eq!(
            mux.data_snapshot().definition.requires_all_triggers,
            !before
        );
    }
}
