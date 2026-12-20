//! Object body subsystem (gutted shell; authored `*ModuleData` live in `generals_sim`).
//!
//! `body_module.rs` is kept intact for shared `BodyModule` / `BodyModuleData` /
//! `BodyModuleInterface` types. All `*ModuleData` types are re-exported verbatim
//! from `generals_sim::object::{active_body,structure_body,hive_structure_body,undead_body}`
//! so `TypeId` and `Main` INI parsing stay identical. Heavyweight runtime structs
//! are minimal zero-logic stubs matching every externally referenced type,
//! constructor, method, and trait implementation.

#![allow(dead_code, unused_imports, unused_variables)]

use std::collections::HashMap;
use std::sync::Arc;

use game_engine::common::ini::ini_damage_fx::DamageFX;
use game_engine::common::thing::module::ModuleDataHandle;

use crate::common::{AsciiString, INVALID_ID, ObjectID, ThingTemplate};
use crate::object::Object;
use crate::object::armor::ArmorTemplate;
use crate::system::engine_stores::WorldServices;

pub mod body_module;
pub use body_module::*;

macro_rules! impl_stub_body_interface {
    ($ty:ty) => {
        impl BodyModuleInterface for $ty {
            fn attempt_damage(&mut self, _damage_info: &mut DamageInfo) -> BodyResult<()> {
                Ok(())
            }

            fn attempt_healing(&mut self, _healing_info: &mut DamageInfo) -> BodyResult<()> {
                Ok(())
            }

            fn estimate_damage(&self, _damage_info: &DamageInfoInput) -> BodyResult<f32> {
                Ok(0.0)
            }

            fn get_health(&self) -> f32 {
                0.0
            }

            fn get_max_health(&self) -> f32 {
                0.0
            }

            fn get_initial_health(&self) -> f32 {
                0.0
            }

            fn get_previous_health(&self) -> f32 {
                0.0
            }

            fn get_subdual_damage_heal_rate(&self) -> u32 {
                0
            }

            fn get_subdual_damage_heal_amount(&self) -> f32 {
                0.0
            }

            fn has_any_subdual_damage(&self) -> bool {
                false
            }

            fn get_current_subdual_damage_amount(&self) -> f32 {
                0.0
            }

            fn get_damage_state(&self) -> BodyDamageType {
                BodyDamageType::Pristine
            }

            fn set_damage_state(&mut self, _new_state: BodyDamageType) -> BodyResult<()> {
                Ok(())
            }

            fn set_aflame(&mut self, _setting: bool) -> BodyResult<()> {
                Ok(())
            }

            fn on_veterancy_level_changed(
                &mut self,
                _old_level: VeterancyLevel,
                _new_level: VeterancyLevel,
                _provide_feedback: bool,
            ) -> BodyResult<()> {
                Ok(())
            }

            fn set_armor_set_flag(&mut self, _armor_type: ArmorSetType) -> BodyResult<()> {
                Ok(())
            }

            fn clear_armor_set_flag(&mut self, _armor_type: ArmorSetType) -> BodyResult<()> {
                Ok(())
            }

            fn test_armor_set_flag(&self, _armor_type: ArmorSetType) -> bool {
                false
            }

            fn get_last_damage_info(&self) -> Option<DamageInfo> {
                None
            }

            fn get_last_damage_timestamp(&self) -> u32 {
                0
            }

            fn get_last_healing_timestamp(&self) -> u32 {
                0
            }

            fn get_clearable_last_attacker(&self) -> ObjectID {
                INVALID_ID
            }

            fn clear_last_attacker(&mut self) {}

            fn get_front_crushed(&self) -> bool {
                false
            }

            fn get_back_crushed(&self) -> bool {
                false
            }

            fn set_initial_health(&mut self, _initial_percent: i32) -> BodyResult<()> {
                Ok(())
            }

            fn set_max_health(
                &mut self,
                _max_health: f32,
                _change_type: MaxHealthChangeType,
            ) -> BodyResult<()> {
                Ok(())
            }

            fn set_front_crushed(&mut self, _crushed: bool) -> BodyResult<()> {
                Err(BodyError::OperationNotSupported)
            }

            fn set_back_crushed(&mut self, _crushed: bool) -> BodyResult<()> {
                Err(BodyError::OperationNotSupported)
            }

            fn apply_damage_scalar(&mut self, _scalar: f32) -> BodyResult<()> {
                Ok(())
            }

            fn get_damage_scalar(&self) -> f32 {
                1.0
            }

            fn internal_change_health(&mut self, _delta: f32) -> BodyResult<()> {
                Ok(())
            }

            fn set_indestructible(&mut self, _indestructible: bool) -> BodyResult<()> {
                Ok(())
            }

            fn is_indestructible(&self) -> bool {
                true
            }

            fn evaluate_visual_condition(&mut self) -> BodyResult<()> {
                Ok(())
            }

            fn update_body_particle_systems(&mut self) -> BodyResult<()> {
                Ok(())
            }
        }
    };
}

pub mod active_body {
    use super::*;

    pub use generals_sim::object::active_body::*;

    pub struct BodyDefinitionCatalog;

    impl BodyDefinitionCatalog {
        pub fn new(
            _rules: Option<&game_engine::common::global_data::GlobalData>,
            _armor: HashMap<String, Arc<ArmorTemplate>>,
            _damage_fx: HashMap<String, Arc<DamageFX>>,
        ) -> Result<Self, String> {
            Ok(Self)
        }
    }

    #[derive(Clone, Copy)]
    pub struct OwnedDamageObservation {
        pub frame: u32,
        pub is_structure: bool,
        pub incoming_source_preferred: Option<bool>,
        pub previous_source_exists: bool,
    }

    pub struct OwnedDamageOutcome {
        pub transition: super::body_module::OwnerHealthTransition,
        pub previous_health: f32,
        pub current_health: f32,
        pub max_health: f32,
        pub last_source: ObjectId,
        pub damaged: bool,
        pub applied: bool,
        pub processed: bool,
        pub start_second_life: bool,
    }

    pub(crate) fn retaliate_nearby_friends(
        _victim: &Object,
        _target: crate::modules::AiCommandTarget<'_>,
    ) {
    }

    #[derive(Debug, Default, Clone, Copy)]
    pub struct ActiveBody;

    impl ActiveBody {
        pub fn new(_module_data: ActiveBodyModuleData) -> Self {
            Self
        }

        pub fn new_with_owner(_module_data: ActiveBodyModuleData, _owner_id: ObjectId) -> Self {
            Self
        }

        pub(crate) fn new_inert_with_owner(
            _module_data: ActiveBodyModuleData,
            _owner_id: ObjectId,
        ) -> Self {
            Self
        }

        pub fn bind_module_data(&mut self, _data: ModuleDataHandle) {}

        pub(crate) fn bind_compatibility_object_template(
            &mut self,
            _template: Arc<dyn ThingTemplate>,
            _world: Option<Arc<WorldServices>>,
        ) -> BodyResult<()> {
            Ok(())
        }

        pub(crate) fn bind_object_template_with_definitions(
            &mut self,
            _template: Arc<dyn ThingTemplate>,
            _definitions: Arc<BodyDefinitionCatalog>,
        ) -> BodyResult<()> {
            Ok(())
        }

        pub fn current_armor_template_name(&self) -> Option<AsciiString> {
            None
        }

        pub fn current_damage_fx_name(&self) -> Option<AsciiString> {
            None
        }

        #[cfg(test)]
        pub(crate) fn validate_native_restore_particles(&self) -> Result<(), String> {
            Ok(())
        }

        #[cfg(test)]
        pub(crate) fn is_bound_to_template_for_test(
            &self,
            _template: &Arc<dyn ThingTemplate>,
        ) -> bool {
            false
        }
    }

    impl_stub_body_interface!(ActiveBody);
}

pub mod inactive_body {
    use super::*;

    #[derive(Debug, Default, Clone, Copy)]
    pub struct InactiveBody;

    impl InactiveBody {
        pub fn new(_module_data: BodyModuleData) -> Self {
            Self
        }

        pub fn new_with_owner(_module_data: BodyModuleData, _owner_id: ObjectId) -> Self {
            Self
        }
    }

    impl_stub_body_interface!(InactiveBody);
}

pub mod structure_body {
    use super::active_body::ActiveBody;
    use super::*;

    pub use generals_sim::object::structure_body::*;

    #[derive(Debug, Default, Clone, Copy)]
    pub struct StructureBody {
        active_body: ActiveBody,
    }

    impl StructureBody {
        pub fn new(_module_data: StructureBodyModuleData, _owner_id: ObjectId) -> Self {
            Self {
                active_body: ActiveBody,
            }
        }

        pub fn active_body(&self) -> &ActiveBody {
            &self.active_body
        }

        pub fn active_body_mut(&mut self) -> &mut ActiveBody {
            &mut self.active_body
        }
    }

    impl_stub_body_interface!(StructureBody);
}

pub mod highlander_body {
    use super::active_body::{ActiveBody, ActiveBodyModuleData};
    use super::*;

    #[derive(Debug, Default, Clone, Copy)]
    pub struct HighlanderBody {
        active_body: ActiveBody,
    }

    impl HighlanderBody {
        pub fn new(_module_data: ActiveBodyModuleData, _owner_id: ObjectId) -> Self {
            Self {
                active_body: ActiveBody,
            }
        }

        pub fn active_body(&self) -> &ActiveBody {
            &self.active_body
        }

        pub fn active_body_mut(&mut self) -> &mut ActiveBody {
            &mut self.active_body
        }
    }

    impl_stub_body_interface!(HighlanderBody);
}

pub mod immortal_body {
    use super::active_body::{ActiveBody, ActiveBodyModuleData};
    use super::*;

    #[derive(Debug, Default, Clone, Copy)]
    pub struct ImmortalBody {
        active_body: ActiveBody,
    }

    impl ImmortalBody {
        pub fn new(_module_data: ActiveBodyModuleData, _owner_id: ObjectId) -> Self {
            Self {
                active_body: ActiveBody,
            }
        }

        pub fn active_body(&self) -> &ActiveBody {
            &self.active_body
        }

        pub fn active_body_mut(&mut self) -> &mut ActiveBody {
            &mut self.active_body
        }
    }

    impl_stub_body_interface!(ImmortalBody);
}

pub mod hive_structure_body {
    use super::structure_body::StructureBody;
    use super::*;

    pub use generals_sim::object::hive_structure_body::*;

    #[derive(Debug, Default, Clone, Copy)]
    pub struct HiveStructureBody {
        structure_body: StructureBody,
    }

    impl HiveStructureBody {
        pub fn new(_module_data: HiveStructureBodyModuleData, _owner_id: ObjectId) -> Self {
            Self {
                structure_body: StructureBody::default(),
            }
        }

        pub fn bind_module_data(&mut self, _data: ModuleDataHandle) {}

        pub fn structure_body(&self) -> &StructureBody {
            &self.structure_body
        }

        pub fn structure_body_mut(&mut self) -> &mut StructureBody {
            &mut self.structure_body
        }
    }

    impl_stub_body_interface!(HiveStructureBody);
}

pub mod undead_body {
    use super::active_body::ActiveBody;
    use super::*;

    pub use generals_sim::object::undead_body::*;

    #[derive(Debug, Default, Clone, Copy)]
    pub struct UndeadBody {
        active_body: ActiveBody,
    }

    impl UndeadBody {
        pub fn new(_module_data: UndeadBodyModuleData, _owner_id: ObjectId) -> Self {
            Self {
                active_body: ActiveBody,
            }
        }

        pub fn bind_module_data(&mut self, _data: ModuleDataHandle) {}

        pub fn active_body(&self) -> &ActiveBody {
            &self.active_body
        }

        pub fn active_body_mut(&mut self) -> &mut ActiveBody {
            &mut self.active_body
        }
    }

    impl_stub_body_interface!(UndeadBody);
}
