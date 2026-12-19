//! Type-erased factory registration for GameClient-owned client update modules.
//!
//! C++ W3DModuleFactory::init registers AnimatedParticleSysBoneClientUpdate,
//! SwayClientUpdate, and BeaconClientUpdate; LaserUpdate is the GameLogic-era
//! client update now owned by this same receiving factory surface.

use super::{
    AnimatedParticleSysBoneClientUpdateModule, BeaconClientUpdateModule, LaserUpdateModule,
    LaserUpdateModuleData, SwayClientUpdateModule,
};
use generals_game_domain::primitives::INVALID_ID;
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

fn laser_update_module_data_factory(ini: Option<&mut INI>) -> Box<dyn ModuleData> {
    let mut data = LaserUpdateModuleData::default();
    if let Some(ini) = ini {
        if let Err(err) = data.parse_from_ini(ini) {
            warn!(
                "Failed to parse LaserUpdate module data at line {}: {}",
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

fn laser_update_module_factory(
    thing: Arc<dyn ModuleThing>,
    module_data: ModuleDataHandle,
) -> Box<dyn Module> {
    Box::new(LaserUpdateModule::new_owned_with_module_data(
        NameKeyGenerator::name_to_key("LaserUpdate"),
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

fn parse_laser_data(
    ini: Option<&mut INI>,
) -> Result<Box<dyn ModuleData>, game_engine::common::ini::INIError> {
    let mut data = LaserUpdateModuleData::default();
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

/// Install the GameClient-owned client-update classes on one factory.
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

    factory.ensure_module_entry(
        ModuleType::ClientUpdate,
        "LaserUpdate",
        ModuleInterfaceType::CLIENT_UPDATE,
    );
    factory.register_override(
        "LaserUpdate",
        ModuleType::ClientUpdate,
        laser_update_module_factory,
        laser_update_module_data_factory,
    )?;
    factory.register_fallible_data_constructor(
        "LaserUpdate",
        ModuleType::ClientUpdate,
        parse_laser_data,
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::name_key_generator::NameKeyNamespace;

    fn parse_laser(body: &str) -> Result<ModuleDataHandle, String> {
        let mut factory = ModuleFactory::new_receiving(NameKeyNamespace::new());
        register_native_client_update_modules(&mut factory).unwrap();
        INI::new()
            .with_inline_source(body, |ini| {
                Ok(factory
                    .new_module_data_from_ini(
                        Some(ini),
                        "LaserUpdate",
                        ModuleType::ClientUpdate,
                        "Laser",
                    )
                    .map_err(|error| error.to_string()))
            })
            .expect("owned inline source")
    }

    #[test]
    fn laser_registration_owns_strict_authored_data() {
        let data = parse_laser(
            "MuzzleParticleSystem = StartFX\n\
             TargetParticleSystem = EndFX\n\
             PunchThroughScalar = 2.5\nEnd\n",
        )
        .expect("typed laser data");
        let data = data.read();
        let data = data
            .as_any()
            .downcast_ref::<LaserUpdateModuleData>()
            .expect("GameClient laser data");
        assert_eq!(data.particle_system_name, "StartFX");
        assert_eq!(data.target_particle_system_name, "EndFX");
        assert_eq!(data.punch_through_scalar, 2.5);
    }

    #[test]
    fn laser_strict_parser_rejects_invalid_numeric_fields() {
        assert!(parse_laser("PunchThroughScalar = invalid\nEnd\n").is_err());
    }
}
