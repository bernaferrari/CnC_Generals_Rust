use std::any::Any;
use std::sync::Arc;

use crate::common::{ObjectID, UnsignedInt};
use crate::modules::{
    OCLUpdateInterface, UPDATE_SLEEP_FOREVER, UpdateModuleInterface, UpdateSleepTime,
};
use game_engine::common::ini::INI;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{
    Module, ModuleData, ModuleDataHandle, ModuleDataRead, NameKeyType, Object as ModuleObject,
    OclUpdateControlInterface, Thing as ModuleThing,
};
use log::warn;

pub use generals_sim::object::ocl_update::{FactionOCLInfo, OCLUpdateModuleData};

#[derive(Debug, Clone)]
pub struct OCLUpdate;

impl OCLUpdate {
    pub fn new(_object_id: ObjectID, _module_data: ModuleDataHandle) -> Self {
        Self
    }

    pub fn tick(&mut self) -> UpdateSleepTime {
        UPDATE_SLEEP_FOREVER
    }

    pub fn reset_timer(&mut self) {}

    pub fn get_countdown_percent(&self) -> f32 {
        0.0
    }

    pub fn get_remaining_frames(&self) -> UnsignedInt {
        0
    }
}

impl UpdateModuleInterface for OCLUpdate {
    fn update_simple(&mut self) -> UpdateSleepTime {
        UPDATE_SLEEP_FOREVER
    }
}

impl OCLUpdateInterface for OCLUpdate {
    fn reset_timer(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    fn get_remaining_frames(&self) -> Option<UnsignedInt> {
        Some(0)
    }

    fn get_countdown_percent(&self) -> Option<f32> {
        Some(0.0)
    }
}

pub struct OCLUpdateModule {
    module_name_key: NameKeyType,
    module_data: ModuleDataHandle,
    update: OCLUpdate,
}

impl OCLUpdateModule {
    pub fn new(
        module_name_key: NameKeyType,
        module_data: ModuleDataHandle,
        owner_id: ObjectID,
    ) -> Self {
        let update = OCLUpdate::new(owner_id, module_data.clone());
        Self {
            module_name_key,
            module_data,
            update,
        }
    }

    pub fn update(&mut self) -> UpdateSleepTime {
        UPDATE_SLEEP_FOREVER
    }

    pub fn reset_timer(&mut self) {}

    pub fn remaining_frames(&mut self) -> UnsignedInt {
        0
    }

    pub fn countdown_percent(&mut self) -> f32 {
        0.0
    }
}

impl Module for OCLUpdateModule {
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

    fn get_ocl_update_control_interface(&mut self) -> Option<&mut dyn OclUpdateControlInterface> {
        Some(self)
    }

    fn get_update_module_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(&mut self.update)
    }

    fn get_sleepy_update_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(&mut self.update)
    }
}

impl OclUpdateControlInterface for OCLUpdateModule {
    fn reset_timer(&mut self) {}

    fn tick_ocl_update(&mut self) {}

    fn remaining_frames(&mut self) -> u32 {
        0
    }

    fn countdown_percent(&mut self) -> f32 {
        0.0
    }
}

pub fn ocl_update_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = OCLUpdateModuleData::default();
    if let Some(ini) = ini {
        if let Err(err) = data.parse_from_ini(ini) {
            warn!(
                "Failed to parse OCLUpdate module data at line {}: {}",
                ini.get_line_num(),
                err
            );
        }
    }
    Box::new(data)
}

pub fn ocl_update_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    assert!(
        module_data.is::<OCLUpdateModuleData>(),
        "OCLUpdateModuleData expected"
    );
    let owner_id = thing
        .as_object()
        .map(ModuleObject::get_object_id)
        .unwrap_or(crate::common::INVALID_ID);
    let module_name_key = NameKeyGenerator::name_to_key("OCLUpdate");
    Box::new(OCLUpdateModule::new(module_name_key, module_data, owner_id))
}
