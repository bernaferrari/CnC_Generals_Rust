//! Type-erased factory registration for GameClient-owned client update modules.
//!
//! C++ W3DModuleFactory::init registers these classes in this exact order:
//! AnimatedParticleSysBoneClientUpdate, SwayClientUpdate, BeaconClientUpdate.

use super::{
    AnimatedParticleSysBoneClientUpdateModule, BeaconClientUpdateModule, SwayClientUpdateModule,
};
use gamelogic::common::INVALID_ID;
use game_engine::common::{
    ini::INI,
    name_key_generator::NameKeyGenerator,
    thing::{
        beacon_client_update::BeaconClientUpdateModuleData,
        module::{
            BaseModuleData, Module, ModuleData, ModuleDataHandle, ModuleInterfaceType, ModuleType,
            Object as ModuleObjectTrait, Thing as ModuleThing,
        },
        module_factory::ModuleFactory,
    },
};
use log::warn;
use std::sync::Arc;

fn resolve_owner_id(thing: &Arc<dyn ModuleThing>) -> u32 {
    thing
        .as_object()
        .map(ModuleObjectTrait::get_object_id)
        .unwrap_or(INVALID_ID)
}

fn beacon_client_update_module_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = BeaconClientUpdateModuleData::default();
    if let Some(ini) = ini {
        if let Err(err) = data.parse_from_ini(ini) {
            warn!(
                "Failed to parse BeaconClientUpdate module data at line {}: {}",
                ini.get_line_num(),
                err
            );
        }
    }
    Box::new(data)
}

fn base_client_update_module_data_factory(_ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    Box::new(BaseModuleData::new())
}

fn beacon_client_update_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    Box::new(BeaconClientUpdateModule::new_with_module_data(
        NameKeyGenerator::name_to_key("BeaconClientUpdate"),
        module_data,
        resolve_owner_id(&thing),
    ))
}

fn sway_client_update_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    Box::new(SwayClientUpdateModule::new_with_module_data(
        NameKeyGenerator::name_to_key("SwayClientUpdate"),
        module_data,
        resolve_owner_id(&thing),
    ))
}

fn animated_particle_sys_bone_client_update_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    Box::new(AnimatedParticleSysBoneClientUpdateModule::new_with_module_data(
        NameKeyGenerator::name_to_key("AnimatedParticleSysBoneClientUpdate"),
        module_data,
        resolve_owner_id(&thing),
    ))
}

fn parse_beacon_data(
    ini: Option<&mut INI>,
) -> Result<Box<dyn ModuleData>, game_engine::common::ini::INIError> {
    let mut data = BeaconClientUpdateModuleData::default();
    if let Some(ini) = ini {
        data.parse_from_ini(ini)?;
    }
    Ok(Box::new(data))
}

fn parse_empty_base_data(
    ini: Option<&mut INI>,
) -> Result<Box<dyn ModuleData>, game_engine::common::ini::INIError> {
    let mut data = BaseModuleData::new();
    if let Some(ini) = ini {
        // C++ ModuleData::buildFieldParse is empty. Empty data still consumes
        // End and rejects unknown authored fields.
        ini.init_from_ini_with_fields(&mut data, &[])?;
    }
    Ok(Box::new(data))
}

/// Install the three GameClient-owned client-update classes on one factory.
///
/// This uses only the existing type-erased factory ABI. Registration order is
/// the C++/compatibility key order; data admission order remains determined by
/// the authored Object stream rather than constructor registration.
pub fn register_native_client_update_modules(factory: &mut ModuleFactory) -> Result<(), String> {
    factory.ensure_module_entry(
        ModuleType::ClientUpdate,
        "AnimatedParticleSysBoneClientUpdate",
        ModuleInterfaceType::CLIENT_UPDATE,
    );
    factory.register_override(
        "AnimatedParticleSysBoneClientUpdate",
        ModuleType::ClientUpdate,
        animated_particle_sys_bone_client_update_module_factory,
        base_client_update_module_data_factory,
    )?;
    factory.register_fallible_data_constructor(
        "AnimatedParticleSysBoneClientUpdate",
        ModuleType::ClientUpdate,
        parse_empty_base_data,
    );

    factory.ensure_module_entry(
        ModuleType::ClientUpdate,
        "SwayClientUpdate",
        ModuleInterfaceType::CLIENT_UPDATE,
    );
    factory.register_override(
        "SwayClientUpdate",
        ModuleType::ClientUpdate,
        sway_client_update_module_factory,
        base_client_update_module_data_factory,
    )?;
    factory.register_fallible_data_constructor(
        "SwayClientUpdate",
        ModuleType::ClientUpdate,
        parse_empty_base_data,
    );

    factory.ensure_module_entry(
        ModuleType::ClientUpdate,
        "BeaconClientUpdate",
        ModuleInterfaceType::CLIENT_UPDATE,
    );
    factory.register_override(
        "BeaconClientUpdate",
        ModuleType::ClientUpdate,
        beacon_client_update_module_factory,
        beacon_client_update_module_data_factory,
    )?;
    factory.register_fallible_data_constructor(
        "BeaconClientUpdate",
        ModuleType::ClientUpdate,
        parse_beacon_data,
    );
    Ok(())
}
