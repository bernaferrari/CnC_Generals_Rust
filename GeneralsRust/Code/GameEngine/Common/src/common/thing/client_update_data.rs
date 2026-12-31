//! ThingTemplate.cpp parses ClientUpdate definitions even when no Drawable
//! is built. The receiving catalog owns the keys and typed data. Only a
//! GameClient installs constructors that instantiate live update modules.
use super::{
    beacon_client_update::BeaconClientUpdateModuleData,
    module::{BaseModuleData, ModuleData, ModuleInterfaceType, ModuleType, NameKeyType},
    module_factory::{FallibleModuleDataProc, ModuleFactory},
};
use crate::common::ini::{FieldParse, INI, INIError};
use std::any::Any;

// LaserUpdate.cpp:30–46. Preserve the C++ field order and defaults.
#[derive(Debug, Clone)]
pub struct LaserUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub particle_system_name: String,
    pub target_particle_system_name: String,
    pub punch_through_scalar: f32,
}

impl Default for LaserUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            particle_system_name: String::new(),
            target_particle_system_name: String::new(),
            punch_through_scalar: 0.0,
        }
    }
}

impl LaserUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, LASER_UPDATE_FIELDS)
    }
}

impl ModuleData for LaserUpdateModuleData {
    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn parse_muzzle_particle_field(
    _ini: &mut INI,
    data: &mut LaserUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = tokens
        .iter()
        .copied()
        .find(|t| *t != "=")
        .ok_or(INIError::InvalidData)?;
    data.particle_system_name = INI::parse_ascii_string(value)?;
    Ok(())
}

fn parse_target_particle_field(
    _ini: &mut INI,
    data: &mut LaserUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = tokens
        .iter()
        .copied()
        .find(|t| *t != "=")
        .ok_or(INIError::InvalidData)?;
    data.target_particle_system_name = INI::parse_ascii_string(value)?;
    Ok(())
}

fn parse_punch_through_field(
    _ini: &mut INI,
    data: &mut LaserUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = tokens
        .iter()
        .copied()
        .find(|t| *t != "=")
        .ok_or(INIError::InvalidData)?;
    data.punch_through_scalar = INI::parse_real(value)?;
    Ok(())
}

const LASER_UPDATE_FIELDS: &[FieldParse<LaserUpdateModuleData>] = &[
    FieldParse {
        token: "MuzzleParticleSystem",
        parse: parse_muzzle_particle_field,
    },
    FieldParse {
        token: "TargetParticleSystem",
        parse: parse_target_particle_field,
    },
    FieldParse {
        token: "PunchThroughScalar",
        parse: parse_punch_through_field,
    },
];

fn parse_beacon_data(ini: Option<&mut INI>) -> Result<Box<dyn ModuleData>, INIError> {
    let mut data = BeaconClientUpdateModuleData::default();
    if let Some(ini) = ini {
        data.parse_from_ini(ini)?;
    }
    Ok(Box::new(data))
}

fn parse_laser_data(ini: Option<&mut INI>) -> Result<Box<dyn ModuleData>, INIError> {
    let mut data = LaserUpdateModuleData::default();
    if let Some(ini) = ini {
        data.parse_from_ini(ini)?;
    }
    Ok(Box::new(data))
}

fn parse_empty_base_data(ini: Option<&mut INI>) -> Result<Box<dyn ModuleData>, INIError> {
    let mut data = BaseModuleData::new();
    if let Some(ini) = ini {
        // C++ ModuleData::buildFieldParse is empty. Empty data still consumes
        // End and rejects unknown authored fields.
        ini.init_from_ini_with_fields(&mut data, &[])?;
    }
    Ok(Box::new(data))
}

/// ModuleFactory.cpp:402,539–541. Original registration keys have already
/// been allocated on the receiving factory before these parsers are bound.
pub fn register_data_parsers(factory: &mut ModuleFactory) {
    const PARSERS: [(&str, FallibleModuleDataProc); 4] = [
        ("AnimatedParticleSysBoneClientUpdate", parse_empty_base_data),
        ("SwayClientUpdate", parse_empty_base_data),
        ("BeaconClientUpdate", parse_beacon_data),
        ("LaserUpdate", parse_laser_data),
    ];
    for (name, parser) in PARSERS {
        factory.ensure_module_entry(
            ModuleType::ClientUpdate,
            name,
            ModuleInterfaceType::CLIENT_UPDATE,
        );
        factory.register_fallible_data_constructor(name, ModuleType::ClientUpdate, parser);
    }
}
