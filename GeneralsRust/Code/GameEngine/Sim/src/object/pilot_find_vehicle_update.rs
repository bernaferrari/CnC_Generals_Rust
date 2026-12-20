//! Authored module data for PilotFindVehicleUpdate.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Authored scan parameters for PilotFindVehicleUpdate.
#[derive(Clone, Debug)]
pub struct PilotFindVehicleUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub scan_rate: u32,
    pub scan_range: f32,
    pub min_health: f32,
}

impl Default for PilotFindVehicleUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            scan_rate: 0,
            scan_range: 0.0,
            min_health: 0.5,
        }
    }
}

impl ModuleData for PilotFindVehicleUpdateModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl PilotFindVehicleUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, PILOT_FIND_VEHICLE_UPDATE_FIELDS)
    }
}

fn first_value_token<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

pub const PILOT_FIND_VEHICLE_UPDATE_FIELDS: &[FieldParse<PilotFindVehicleUpdateModuleData>] = &[
    FieldParse {
        token: "ScanRate",
        parse: |_ini, data, tokens| {
            data.scan_rate = INI::parse_duration_unsigned_int(first_value_token(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ScanRange",
        parse: |_ini, data, tokens| {
            data.scan_range = INI::parse_real(first_value_token(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "MinHealth",
        parse: |_ini, data, tokens| {
            data.min_health = INI::parse_real(first_value_token(tokens)?)?;
            Ok(())
        },
    },
];
