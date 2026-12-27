use std::any::Any;

use crate::common::{AsciiString, ObjectID, Real};
use crate::damage::DamageInfo;
use crate::modules::{
    BehaviorModuleInterface, SlavedUpdateInterface, UpdateModuleInterface, UpdateSleepTime,
};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{Module, ModuleDataHandle, ModuleDataRead, NameKeyType};

pub use generals_sim::object::slaved_update::SlavedUpdateModuleData;

impl crate::common::types::ModuleData for SlavedUpdateModuleData {}

#[derive(Debug)]
pub struct SlavedUpdate {
    module_data: ModuleDataHandle,
}

impl SlavedUpdate {
    pub fn new(
        _object_id: ObjectID,
        module_data: ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Self { module_data })
    }
}

impl UpdateModuleInterface for SlavedUpdate {
    fn update_simple(&mut self) -> UpdateSleepTime {
        UpdateSleepTime::Forever
    }
}

impl BehaviorModuleInterface for SlavedUpdate {
    fn get_module_name(&self) -> &'static str {
        "SlavedUpdate"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }
}

impl SlavedUpdateInterface for SlavedUpdate {
    fn slaved_update(&mut self, _object_id: ObjectID, _delta_time: Real) {}

    fn slaver_id(&self) -> Option<ObjectID> {
        None
    }

    fn on_enslave(
        &mut self,
        _master_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    fn is_self_tasking(&self) -> bool {
        false
    }

    fn on_slaver_die(
        &mut self,
        _damage_info: Option<&DamageInfo>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    fn on_slaver_damage(
        &mut self,
        _damage_info: &mut DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
}

pub struct SlavedUpdateModule {
    behavior: SlavedUpdate,
    module_name_key: NameKeyType,
    module_data: ModuleDataHandle,
}

impl SlavedUpdateModule {
    pub fn new(
        mut behavior: SlavedUpdate,
        module_name: &AsciiString,
        module_data: ModuleDataHandle,
    ) -> Self {
        let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
        behavior.module_data = module_data.clone();
        Self {
            behavior,
            module_name_key,
            module_data,
        }
    }

    pub fn behavior_mut(&mut self) -> &mut SlavedUpdate {
        &mut self.behavior
    }
}

impl Module for SlavedUpdateModule {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.module_data)
    }

    fn get_update_module_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self.behavior_mut())
    }
}
