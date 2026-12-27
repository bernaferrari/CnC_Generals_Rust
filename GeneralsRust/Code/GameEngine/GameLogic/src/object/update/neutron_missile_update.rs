use std::any::Any;
use std::sync::Arc;

use crate::prelude::*;
use game_engine::common::ini::INI;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{
    Module, ModuleData as EngineModuleData, ModuleDataHandle, ModuleDataRead, NameKeyType,
    Object as ModuleObject, Thing as ModuleThing,
};
use log::warn;

pub use generals_sim::object::neutron_missile_update::NeutronMissileUpdateModuleData;

#[derive(Debug, Clone)]
pub struct NeutronMissileUpdate {
    module_data: ModuleDataHandle,
    module_name_key: NameKeyType,
}

impl NeutronMissileUpdate {
    pub fn new(_thing: ThingId, module_data: ModuleDataHandle, module_name: &AsciiString) -> Self {
        Self {
            module_data,
            module_name_key: NameKeyGenerator::name_to_key(module_name.as_str()),
        }
    }

    pub fn projectile_handle_collision(
        &mut self,
        _other: Option<ObjectId>,
        _ctx: &mut UpdateContext<'_>,
    ) -> bool {
        false
    }

    pub fn on_die(&mut self, _damage_info: &DamageInfo) {}

    pub fn update(&mut self, _ctx: &mut UpdateContext<'_>) -> UpdateSleepTime {
        UpdateSleepTime::Forever
    }
}

impl Module for NeutronMissileUpdate {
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
}

pub fn neutron_missile_update_data_factory(ini: Option<&mut INI>) -> Box<dyn EngineModuleData> {
    let mut data = NeutronMissileUpdateModuleData::default();
    if let Some(ini) = ini {
        if let Err(err) = data.parse_from_ini(ini) {
            warn!(
                "Failed to parse NeutronMissileUpdate data at line {}: {}",
                ini.get_line_num(),
                err
            );
        }
    }
    Box::new(data)
}

pub fn neutron_missile_update_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    assert!(
        module_data.is::<NeutronMissileUpdateModuleData>(),
        "NeutronMissileUpdateModuleData expected"
    );
    let object_id = thing
        .as_object()
        .map(ModuleObject::get_object_id)
        .unwrap_or(INVALID_OBJECT_ID);
    Box::new(NeutronMissileUpdate::new(
        object_id,
        module_data,
        &AsciiString::from("NeutronMissileUpdate"),
    ))
}
