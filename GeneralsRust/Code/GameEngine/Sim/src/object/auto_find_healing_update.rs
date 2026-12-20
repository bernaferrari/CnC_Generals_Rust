//! Authored module data for AutoFindHealingUpdate.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Authored scan/threshold parameters for AutoFindHealingUpdate.
#[derive(Clone, Debug)]
pub struct AutoFindHealingUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub scan_frames: u32,
    pub scan_range: f32,
    pub never_heal: f32,
    pub always_heal: f32,
}

impl Default for AutoFindHealingUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            scan_frames: 0,
            scan_range: 0.0,
            never_heal: 0.95,
            always_heal: 0.25,
        }
    }
}

impl ModuleData for AutoFindHealingUpdateModuleData {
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

impl AutoFindHealingUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, AUTO_FIND_HEALING_UPDATE_FIELDS)
    }
}

fn required_value<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    match tokens {
        ["=", value, ..] => Ok(*value),
        [value, ..] if *value != "=" => Ok(*value),
        _ => Err(INIError::InvalidData),
    }
}

pub const AUTO_FIND_HEALING_UPDATE_FIELDS: &[FieldParse<AutoFindHealingUpdateModuleData>] = &[
    FieldParse {
        token: "ScanRate",
        parse: |_ini, data, tokens| {
            data.scan_frames = INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ScanRange",
        parse: |_ini, data, tokens| {
            data.scan_range = INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "NeverHeal",
        parse: |_ini, data, tokens| {
            data.never_heal = INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "AlwaysHeal",
        parse: |_ini, data, tokens| {
            data.always_heal = INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
];
