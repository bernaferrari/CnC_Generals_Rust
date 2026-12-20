//! FXListDie - Plays visual effects when the object dies
//!
//! Original C++ location: GameLogic/Module/FXListDie.h/.cpp
//! Original C++ Author: Steven Johnson, January 2002
//! Rust conversion: 2025

use crate::upgrade::modules::upgrade_mux::UpgradeMuxRuntime;
use super::{DieModule, DieModuleInterface};
use crate::common::UpgradeMaskType;
use crate::damage::DamageInfo;
use crate::helpers::{TheFXListStore, TheGameLogic};
use crate::object::Object;
use crate::upgrade::{UpgradeMask, UpgradeMux};
use std::sync::{Arc, RwLock};

pub use generals_sim::object::die_name_data::FXListDieModuleData;

impl crate::common::types::ModuleData for FXListDieModuleData {}

/// FXListDie - Plays visual and audio effects on death
///
/// This module is responsible for playing particle effects, sounds, and
/// other visual feedback when an object dies. It can be tied to the
/// upgrade system to only play effects when certain upgrades are present.
///
/// Effects can be oriented toward the damage dealer (e.g., explosion
/// points toward the attacker) or positioned at the object location.
/// (Matches C++ FXListDie)
#[derive(Debug)]
pub struct FXListDie {
    base: DieModule<FXListDieModuleData>,
    /// Upgrade mux state
    upgrade_mux: UpgradeMux,
}

impl FXListDie {
    /// Create a new FXListDie module
    pub fn new(object: Arc<RwLock<Object>>, module_data: super::ModuleDataHandle) -> Self {
        let view = super::ModuleDataView::new(module_data.clone(), |data| {
            &data.as_any().downcast_ref::<FXListDieModuleData>()
                .expect("incorrect FXListDie module data").upgrade_mux_data
        });
        let initially_active = {
            let guard = module_data.read();
            guard.as_any().downcast_ref::<FXListDieModuleData>()
                .expect("incorrect FXListDie module data").initially_active
        };
        let mut upgrade_mux = UpgradeMux::new_shared(view);
        if initially_active {
            if let Ok(mut obj_guard) = object.write() {
                let data = upgrade_mux.data_snapshot();
                data.perform_upgrade_fx(&mut obj_guard);
                data.process_upgrade_removal(&mut obj_guard);
            }
            upgrade_mux.set_upgrade_executed(true);
        }
        Self {
            base: DieModule::new(object, module_data),
            upgrade_mux,
        }
    }

    /// Get module name
    pub fn get_module_name() -> &'static str {
        "FXListDie"
    }

    /// Check if the module is currently active (upgraded)
    fn is_upgrade_active(&self) -> bool {
        self.upgrade_mux.is_already_upgraded()
    }

    /// Check if conflicting upgrades are present
    fn check_conflicting_upgrades(&self, object: &Object) -> bool {
        let (_activation, conflicting) = self.upgrade_mux.activation_masks();
        if !conflicting.any() {
            return false;
        }
        let conflicting_bits = UpgradeMaskType::from_bits_retain(conflicting.to_bits());
        if object.completed_upgrades().intersects(conflicting_bits) {
            return true;
        }
        object
            .with_controlling_player(|player_guard| {
                player_guard
                    .get_completed_upgrade_mask()
                    .intersects(conflicting_bits)
            })
            .unwrap_or(false)
    }

    /// Play the death FX
    fn play_death_fx(&self, object: &Object, damage_info: &DamageInfo) {
        let module_data = self.base.module_data.read();
        let fx_name = match &module_data.default_death_fx {
            Some(fx) => fx,
            None => return, // No FX to play
        };

        let Some(fx_list) = TheFXListStore::find_fx_list(fx_name.as_str()) else {
            return;
        };

        if module_data.orient_to_object {
            let source_id = TheGameLogic::find_object_by_id(damage_info.input.source_id)
                .map(|_| damage_info.input.source_id);
            let _ = fx_list.do_fx_obj_ids(object.get_id(), source_id, None);
        } else {
            let _ = fx_list.do_fx_at_position(object.get_position());
        }
    }
}

impl DieModuleInterface for FXListDie {
    /// Called when the object dies - plays death effects
    /// (Matches C++ FXListDie::onDie)
    fn on_die(&mut self, object: &mut Object, damage_info: &DamageInfo) {
        // Check if upgrade is active
        if !self.is_upgrade_active() {
            return;
        }

        // Check if this die module should activate
        if !self.is_die_applicable(
            object,
            damage_info,
            &self.base.module_data.read().base.die_mux_data,
        ) {
            return;
        }

        // Check for conflicting upgrades
        if self.check_conflicting_upgrades(object) {
            return;
        }

        log::debug!(
            "FXListDie: Object {} died, playing death FX",
            object.get_id()
        );

        // Play the death effects
        self.play_death_fx(object, damage_info);
    }
}

impl crate::modules::UpgradeModuleInterface for FXListDie {
    fn can_upgrade(&mut self, _upgrade_mask: UpgradeMaskType) -> bool {
        !self.upgrade_mux.is_already_upgraded()
    }

    fn apply_upgrade(&mut self, upgrade_mask: UpgradeMaskType) -> bool {
        if self.upgrade_mux.is_already_upgraded() {
            return false;
        }

        let key_mask = UpgradeMask::from_bits_retain(upgrade_mask.bits());
        if !self.upgrade_mux.would_upgrade(key_mask) {
            return false;
        }

        let data = self.upgrade_mux.data_snapshot();
        let applied = self.base.with_object_mut(|obj_guard| {
            data.perform_upgrade_fx(obj_guard);
            data.process_upgrade_removal(obj_guard);
        });
        if applied.is_none() {
            return false;
        }
        self.upgrade_mux.set_upgrade_executed(true);
        true
    }

    fn remove_upgrade(&mut self, upgrade_mask: UpgradeMaskType) {
        let key_mask = UpgradeMask::from_bits_retain(upgrade_mask.bits());
        let _ = self.upgrade_mux.reset_upgrade(key_mask);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::ini::INI;
    use generals_sim::object::die_name_data::FX_LIST_DIE_FIELDS;

    fn parse_field(data: &mut FXListDieModuleData, token: &str, values: &[&str]) {
        let field = FX_LIST_DIE_FIELDS
            .iter()
            .find(|field| field.token == token)
            .expect("field exists");
        let mut ini = INI::new();
        (field.parse)(&mut ini, data, values).expect("field parses");
    }

    #[test]
    fn test_fx_list_die_module_data_default() {
        let data = FXListDieModuleData::default();
        assert_eq!(data.default_death_fx, None);
        assert_eq!(data.orient_to_object, true);
        assert_eq!(data.initially_active, true);
        assert_eq!(data.upgrade_mux_data.definition.trigger_upgrade_names.len(), 0);
        assert_eq!(data.upgrade_mux_data.definition.conflicting_upgrade_names.len(), 0);
        assert_eq!(data.upgrade_mux_data.definition.requires_all_triggers, false);
    }

    #[test]
    fn upgrade_mux_reads_live_definition() {
        let mut definition = FXListDieModuleData::default();
        definition.initially_active = false;
        let data = super::super::ModuleDataHandle::new(definition);
        let object = Arc::new(RwLock::new(Object::new_test(42, 100.0)));
        let module = FXListDie::new(object, data.clone());
        assert!(super::super::ModuleDataHandle::ptr_eq(&data, module.base.module_data.handle()));
        assert!(!module.upgrade_mux.data_snapshot().definition.requires_all_triggers);
        {
            let mut guard = data.write();
            let any: &mut dyn std::any::Any = &mut *guard;
            any.downcast_mut::<FXListDieModuleData>().unwrap().upgrade_mux_data.definition.requires_all_triggers = true;
        }
        assert!(module.upgrade_mux.data_snapshot().definition.requires_all_triggers);
    }

    #[test]
    fn test_fx_list_die_module_name() {
        assert_eq!(FXListDie::get_module_name(), "FXListDie");
    }

    #[test]
    fn test_fx_list_die_with_fx() {
        let mut data = FXListDieModuleData::default();
        data.default_death_fx = Some("FX_TankExplosion".to_string());
        assert!(data.default_death_fx.is_some());
        assert_eq!(data.default_death_fx.unwrap(), "FX_TankExplosion");
    }

    #[test]
    fn test_fx_list_die_orientation_options() {
        let mut data = FXListDieModuleData::default();
        data.orient_to_object = false;
        assert_eq!(data.orient_to_object, false);
    }

    #[test]
    fn fx_list_die_fields_accept_ini_equals_token() {
        let mut data = FXListDieModuleData::default();

        parse_field(&mut data, "StartsActive", &["=", "No"]);
        parse_field(&mut data, "DeathFX", &["=", "FX_TankExplosion"]);
        parse_field(&mut data, "OrientToObject", &["=", "No"]);
        parse_field(&mut data, "TriggeredBy", &["=", "Upgrade_A", "Upgrade_B"]);
        parse_field(&mut data, "ConflictsWith", &["=", "Upgrade_C"]);
        parse_field(&mut data, "RemovesUpgrades", &["=", "Upgrade_D"]);
        parse_field(&mut data, "RequiresAllTriggers", &["=", "Yes"]);

        assert!(!data.initially_active);
        assert_eq!(data.default_death_fx.as_deref(), Some("FX_TankExplosion"));
        assert!(!data.orient_to_object);
        assert_eq!(
            data.upgrade_mux_data.definition
                .trigger_upgrade_names
                .iter()
                .map(|name| name.as_str())
                .collect::<Vec<_>>(),
            vec!["Upgrade_A", "Upgrade_B"]
        );
        assert_eq!(
            data.upgrade_mux_data.definition.conflicting_upgrade_names[0].as_str(),
            "Upgrade_C"
        );
        assert_eq!(
            data.upgrade_mux_data.definition.removal_upgrade_names[0].as_str(),
            "Upgrade_D"
        );
        assert!(data.upgrade_mux_data.definition.requires_all_triggers);
    }

    #[test]
    fn fx_list_die_death_fx_none_skips_equals_separator() {
        let mut data = FXListDieModuleData::default();

        parse_field(&mut data, "DeathFX", &["=", "None"]);

        assert!(data.default_death_fx.is_none());
    }
}
