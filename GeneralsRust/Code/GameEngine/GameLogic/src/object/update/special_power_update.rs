use std::any::Any;
use std::sync::{RwLock, Weak};

use crate::common::science::{SCIENCE_INVALID, ScienceType};
use crate::common::{Coord3D, ObjectID};
use crate::modules::{
    BehaviorModuleInterface, SpecialPowerUpdateInterface, UPDATE_SLEEP_FOREVER,
    UpdateModuleInterface, UpdateSleepTime,
};
use crate::object::Object as GameObject;
use crate::object::special_power_module::Waypoint;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{Module, ModuleDataHandle, ModuleDataRead, NameKeyType};

pub use generals_game_domain::command_options::SpecialPowerCommandOption;
pub use generals_sim::object::special_power_update::SpecialPowerUpdateModuleData;

#[derive(Debug, Clone)]
pub struct SpecialPowerUpdateModule {
    owner_object_id: u32,
    module_data: ModuleDataHandle,
}

impl SpecialPowerUpdateModule {
    pub fn new(owner_object_id: u32, _object: Weak<RwLock<GameObject>>) -> Self {
        Self {
            owner_object_id,
            module_data: ModuleDataHandle::new(SpecialPowerUpdateModuleData::default()),
        }
    }

    pub fn does_special_power_update_pass_science_test(&self) -> bool {
        true
    }

    pub fn get_extra_required_science(&self) -> ScienceType {
        SCIENCE_INVALID
    }

    pub fn load_post_process(&mut self) {}
}

impl SpecialPowerUpdateInterface for SpecialPowerUpdateModule {
    fn does_special_power_update_pass_science_test(&self) -> bool {
        true
    }

    fn get_extra_required_science(&self) -> ScienceType {
        SCIENCE_INVALID
    }

    fn initiate_intent_to_do_special_power(
        &mut self,
        _special_power_template: &crate::object::SpecialPowerTemplate,
        _target_obj: Option<ObjectID>,
        _target_pos: Option<&Coord3D>,
        _waypoint: Option<&Waypoint>,
        _command_options: SpecialPowerCommandOption,
    ) -> bool {
        false
    }

    fn is_special_ability(&self) -> bool {
        false
    }

    fn is_special_power(&self) -> bool {
        true
    }

    fn is_active(&self) -> bool {
        false
    }

    fn get_command_option(&self) -> SpecialPowerCommandOption {
        SpecialPowerCommandOption::NONE
    }

    fn does_special_power_have_overridable_destination_active(&self) -> bool {
        false
    }

    fn does_special_power_have_overridable_destination(&self) -> bool {
        false
    }

    fn set_special_power_overridable_destination(&mut self, _location: &Coord3D) {}

    fn is_power_currently_in_use(
        &self,
        _command: Option<&crate::command_button::CommandButton>,
    ) -> bool {
        false
    }
}

impl UpdateModuleInterface for SpecialPowerUpdateModule {
    fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        Ok(UPDATE_SLEEP_FOREVER)
    }
}

impl BehaviorModuleInterface for SpecialPowerUpdateModule {
    fn get_module_name(&self) -> &'static str {
        "SpecialPowerUpdateModule"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_special_power_update_interface(
        &mut self,
    ) -> Option<&mut dyn SpecialPowerUpdateInterface> {
        Some(self)
    }
}

impl Module for SpecialPowerUpdateModule {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn get_module_name_key(&self) -> NameKeyType {
        NameKeyGenerator::name_to_key("SpecialPowerUpdate")
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> ModuleDataRead<'_> {
        ModuleDataRead::shared(&self.module_data)
    }
}
