//! Die Module base traits, wrappers, and shared data re-exports.
//!
//! Concrete runtime die modules under `object/die/` were retired; INI module
//! data parsing remains on `generals_sim::object::{die_module_data, die_name_data,
//! rebuild_hole_expose_die}` and is wired through `contain_module_overrides`.

use crate::common::{AsAny, AsciiString, NameKeyType, ObjectID, VeterancyLevel};
use crate::damage::DamageInfo;
use crate::object::Object;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{
    Module, ModuleData as EngineModuleData, ModuleDataHandle, ModuleDataRead, ModuleDataView,
};
use std::any::Any;
use std::sync::{Arc, RwLock};

/// Wave 323: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

/// C++ GlobalData.cpp:810 default `m_gravity = -1.0f`.
pub(crate) fn current_gravity() -> f32 {
    game_engine::common::ini::get_global_data()
        .map(|data| data.read().gravity)
        .unwrap_or(-1.0)
}

/// C++ Thing.cpp:312 `getHeightAboveTerrain() > -(3*3)*m_gravity`.
pub(crate) fn is_significantly_above_terrain_height(
    height_above_terrain: f32,
    gravity: f32,
) -> bool {
    height_above_terrain > -(3.0 * 3.0) * gravity
}

pub use generals_sim::damage::flag_parsing::{
    parse_death_type_flags_tokens, parse_veterancy_level_flags_tokens,
};
pub use generals_sim::object::die_module_data::{
    DIE_MODULE_DATA_FIELDS, DieModuleData, DieMuxData, ObjectStatusMask,
    VETERANCY_LEVEL_FLAGS_ALL, VETERANCY_LEVEL_FLAGS_NONE, VeterancyLevelFlags,
    get_veterancy_level_flag, parse_die_mux_death_types, parse_die_mux_exempt_status,
    parse_die_mux_required_status, parse_die_mux_veterancy_levels,
    parse_object_status_mask_tokens,
};

/// Extension methods on [`DieMuxData`] that inspect live `Object` and `DamageInfo` state.
pub trait DieMuxDataExt {
    /// Check if this die module is applicable given the object and damage info
    /// (matches C++ DieMuxData::isDieApplicable)
    fn is_die_applicable(&self, obj: &Object, damage_info: &DamageInfo) -> bool;

    fn is_die_applicable_snapshot(
        &self,
        obj_veterancy_level: VeterancyLevel,
        obj_status_bits: ObjectStatusMask,
        damage_info: &DamageInfo,
    ) -> bool;
}

impl DieMuxDataExt for DieMuxData {
    fn is_die_applicable(&self, obj: &Object, damage_info: &DamageInfo) -> bool {
        self.is_die_applicable_snapshot(
            obj.get_veterancy_level(),
            ObjectStatusMask::from_bits_truncate(obj.get_status_bits().bits()),
            damage_info,
        )
    }

    fn is_die_applicable_snapshot(
        &self,
        obj_veterancy_level: VeterancyLevel,
        obj_status_bits: ObjectStatusMask,
        damage_info: &DamageInfo,
    ) -> bool {
        self.is_die_applicable_for_death(
            obj_veterancy_level,
            obj_status_bits,
            damage_info.input.death_type,
        )
    }
}

impl crate::common::types::ModuleData for DieModuleData {}

/// Base trait for all die modules (matches C++ DieModuleInterface)
pub trait DieModuleInterface: Send + Sync + std::fmt::Debug + AsAny + Any {
    /// Called when the object dies
    /// (matches C++ DieModuleInterface::onDie)
    fn on_die(&mut self, object: &mut Object, damage_info: &DamageInfo);

    /// Check if this die module is applicable for the given damage
    fn is_die_applicable(
        &self,
        object: &Object,
        damage_info: &DamageInfo,
        die_mux_data: &DieMuxData,
    ) -> bool {
        die_mux_data.is_die_applicable(object, damage_info)
    }

    /// Optional creator metadata hook used by SpecialPowerCompletionDie.
    fn set_creator(&mut self, _creator_id: ObjectID) {}

    /// Optional script-engine notification hook used by SpecialPowerCompletionDie.
    /// Returns true when the module handled the notification.
    fn notify_script_engine_with_player_index(&self, _player_index: Option<usize>) -> bool {
        false
    }
}

/// Base struct for die modules with common functionality
#[derive(Debug)]
pub struct DieModule<T: EngineModuleData> {
    pub module_data: ModuleDataView<T>,
    pub object_id: ObjectID,
}

impl<T: EngineModuleData> DieModule<T> {
    /// Create a new die module
    pub fn new(object: Arc<RwLock<Object>>, module_data: ModuleDataHandle) -> Self {
        let object_id = object
            .read()
            .ok()
            .map(|g| g.get_id())
            .unwrap_or(crate::common::INVALID_ID);
        Self::new_for_object_id(object_id, module_data)
    }

    pub(crate) fn new_for_object_id(object_id: ObjectID, module_data: ModuleDataHandle) -> Self {
        Self {
            module_data: ModuleDataView::new(module_data, |data| {
                data.as_any()
                    .downcast_ref::<T>()
                    .expect("incorrect die module data")
            }),
            object_id,
        }
    }

    /// Get the shared module data.
    pub fn get_module_data(&self) -> &ModuleDataView<T> {
        &self.module_data
    }

    /// Resolve the owner object for the duration of an op.
    pub fn get_object_id(&self) -> ObjectID {
        self.object_id
    }

    pub fn with_object<R>(&self, f: impl FnOnce(&Object) -> R) -> Option<R> {
        // Wave 323: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        let id = self.get_object_id();
        if id == crate::common::INVALID_ID {
            return None;
        }
        crate::object::registry::OBJECT_REGISTRY.with_object(id, f)
    }

    pub fn with_object_mut<R>(&self, f: impl FnOnce(&mut Object) -> R) -> Option<R> {
        // Wave 323: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        let id = self.get_object_id();
        if id == crate::common::INVALID_ID {
            return None;
        }
        crate::object::registry::OBJECT_REGISTRY.with_object_mut(id, f)
    }

    /// Short-lived Arc resolve; prefer `with_object` / `get_object_id`.
    pub fn get_object(&self) -> Option<Arc<RwLock<Object>>> {
        // Wave 323: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        let id = self.get_object_id();
        if id == crate::common::INVALID_ID {
            return None;
        }
        crate::object::registry::OBJECT_REGISTRY.get_object(id)
    }
}

/// Module wrapper that exposes die modules through the shared Module system.
#[derive(Debug)]
pub struct DieModuleWrapper {
    module_name_key: NameKeyType,
    module_data: ModuleDataHandle,
    object_id: ObjectID,
    die_module: Box<dyn DieModuleInterface>,
}

impl DieModuleWrapper {
    pub fn new(
        module_name: &AsciiString,
        module_data: ModuleDataHandle,
        object: Arc<RwLock<Object>>,
        die_module: Box<dyn DieModuleInterface>,
    ) -> Self {
        let object_id = object
            .read()
            .ok()
            .map(|g| g.get_id())
            .unwrap_or(crate::common::INVALID_ID);
        Self::new_for_object_id(module_name, module_data, object_id, die_module)
    }

    pub(crate) fn new_for_object_id(
        module_name: &AsciiString,
        module_data: ModuleDataHandle,
        object_id: ObjectID,
        die_module: Box<dyn DieModuleInterface>,
    ) -> Self {
        Self {
            module_name_key: NameKeyGenerator::name_to_key(module_name.as_str()),
            module_data,
            object_id,
            die_module,
        }
    }

    pub(crate) fn owned_instant_death(
        &mut self,
    ) -> Option<&mut crate::object::behavior::instant_death_behavior::InstantDeathBehavior> {
        self.die_module.as_mut().as_any_mut().downcast_mut()
    }

    pub(crate) fn destroy_die_applicable(
        &self,
        _owner: &Object,
        _damage: &DamageInfo,
    ) -> Option<bool> {
        None
    }

    pub(crate) fn on_create_object_die_with_owner(
        &mut self,
        _owner: &mut Object,
        _damage: &DamageInfo,
    ) -> bool {
        false
    }

    pub(crate) fn on_rebuild_hole_die_with_owner(
        &mut self,
        _owner: &mut Object,
        _damage: &DamageInfo,
    ) -> bool {
        false
    }
}

impl Module for DieModuleWrapper {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.module_data)
    }
}

impl crate::modules::DieModuleInterface for DieModuleWrapper {
    fn on_die(
        &mut self,
        damage: &DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Wave 323: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }

        let object_id = self.object_id;
        if object_id == crate::common::INVALID_ID {
            return Err("die module wrapper object unavailable".into());
        }
        let die_module = &mut self.die_module;
        let applied =
            crate::object::registry::OBJECT_REGISTRY.with_object_mut(object_id, |object| {
                die_module.on_die(object, damage);
            });
        if applied.is_none() {
            return Err("die module wrapper object unavailable".into());
        }
        Ok(())
    }

    fn set_creator(&mut self, creator_id: ObjectID) {
        self.die_module.set_creator(creator_id);
    }

    fn notify_script_engine_with_player_index(&self, player_index: Option<usize>) -> bool {
        self.die_module
            .notify_script_engine_with_player_index(player_index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::damage::{DEATH_TYPE_FLAGS_ALL, DeathType};

    #[test]
    fn test_die_mux_data_default() {
        let mux = DieMuxData::default();
        assert_eq!(mux.death_types, DEATH_TYPE_FLAGS_ALL);
        assert_eq!(mux.veterancy_levels, VETERANCY_LEVEL_FLAGS_ALL);
        assert_eq!(mux.exempt_status, ObjectStatusMask::NONE);
        assert_eq!(mux.required_status, ObjectStatusMask::NONE);
    }

    #[test]
    fn test_veterancy_level_flag() {
        let flags = VETERANCY_LEVEL_FLAGS_ALL;
        assert!(get_veterancy_level_flag(flags, VeterancyLevel::Regular));
        assert!(get_veterancy_level_flag(flags, VeterancyLevel::Veteran));
        assert!(get_veterancy_level_flag(flags, VeterancyLevel::Elite));
        assert!(get_veterancy_level_flag(flags, VeterancyLevel::Heroic));
    }

    #[test]
    fn test_object_status_mask() {
        let mask = ObjectStatusMask::ALL;
        assert!(mask.contains(ObjectStatusMask::ALL));

        let none = ObjectStatusMask::NONE;
        assert!(!none.intersects(ObjectStatusMask::ALL));
    }

    #[test]
    fn parse_death_types_starts_from_all_like_cpp() {
        // C++ INI.cpp:1819 DeathTypeFlags flags = DEATH_TYPE_FLAGS_ALL
        let flags = parse_death_type_flags_tokens(&["-SUICIDED"]).unwrap();
        assert_ne!(flags, crate::damage::DEATH_TYPE_FLAGS_NONE);
        assert!(!crate::damage::get_death_type_flag(
            flags,
            DeathType::Suicided
        ));
        assert!(crate::damage::get_death_type_flag(
            flags,
            DeathType::Crushed
        ));
    }

    #[test]
    fn parse_veterancy_levels_starts_from_all_like_cpp() {
        // C++ INI.cpp:1729 VeterancyLevelFlags flags = VETERANCY_LEVEL_FLAGS_ALL
        let flags = parse_veterancy_level_flags_tokens(&["-HEROIC"]).unwrap();
        assert_ne!(flags, VETERANCY_LEVEL_FLAGS_NONE);
        assert!(!get_veterancy_level_flag(flags, VeterancyLevel::Heroic));
        assert!(get_veterancy_level_flag(flags, VeterancyLevel::Regular));
    }

    #[test]
    fn original_die_flags_reject_unknown_and_unsigned_names() {
        for tokens in [&["NORMAL"][..], &["+UNKNOWN"][..], &["ALL", "-"][..]] {
            assert!(parse_death_type_flags_tokens(tokens).is_err());
        }
        for tokens in [&["REGULAR"][..], &["+UNKNOWN"][..], &["ALL", "-"][..]] {
            assert!(parse_veterancy_level_flags_tokens(tokens).is_err());
        }
        let flags =
            parse_death_type_flags_tokens(&["NONE", "+NORMAL", "+CRUSHED", "-NORMAL"]).unwrap();
        assert!(!crate::damage::get_death_type_flag(
            flags,
            DeathType::Normal
        ));
        assert!(crate::damage::get_death_type_flag(
            flags,
            DeathType::Crushed
        ));
    }

    #[test]
    fn shared_die_predicate_uses_exact_supplied_death_veterancy_and_status() {
        let mux = DieMuxData {
            death_types: parse_death_type_flags_tokens(&["NONE", "+NORMAL"]).unwrap(),
            veterancy_levels: parse_veterancy_level_flags_tokens(&["NONE", "+VETERAN"]).unwrap(),
            required_status: parse_object_status_mask_tokens(&["HIJACKED", "IS_ATTACKING"])
                .unwrap(),
            exempt_status: parse_object_status_mask_tokens(&["BOOBY_TRAPPED"]).unwrap(),
        };
        let required = parse_object_status_mask_tokens(&["HIJACKED", "IS_ATTACKING"]).unwrap();
        assert!(mux.is_die_applicable_for_death(
            VeterancyLevel::Veteran,
            required,
            DeathType::Normal
        ));
        assert!(!mux.is_die_applicable_for_death(
            VeterancyLevel::Regular,
            required,
            DeathType::Normal
        ));
        assert!(!mux.is_die_applicable_for_death(
            VeterancyLevel::Veteran,
            required,
            DeathType::Crushed
        ));
        assert!(!mux.is_die_applicable_for_death(
            VeterancyLevel::Veteran,
            parse_object_status_mask_tokens(&["HIJACKED"]).unwrap(),
            DeathType::Normal
        ));
        assert!(!mux.is_die_applicable_for_death(
            VeterancyLevel::Veteran,
            required | mux.exempt_status,
            DeathType::Normal
        ));
    }

    #[test]
    fn significantly_above_terrain_uses_nine_with_default_gravity() {
        // C++ Thing.cpp:308-313 with GlobalData.cpp:810 gravity -1 → 9.0
        assert!(!is_significantly_above_terrain_height(1.0, -1.0));
        assert!(!is_significantly_above_terrain_height(9.0, -1.0));
        assert!(is_significantly_above_terrain_height(9.1, -1.0));
        assert_eq!(-(3.0 * 3.0) * -1.0, 9.0);
    }
}
