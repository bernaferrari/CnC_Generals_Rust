//! Upgrade Mux System
//!
//! Base functionality for modules that respond to upgrade triggers.
//! Matches C++ UpgradeMux and UpgradeMuxData from UpgradeModule.h/.cpp
//!
//! Original C++ Authors: Johnson, Day, Smallwood, September 2002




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
