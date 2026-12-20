//! Authored module data for AutoFindHealingUpdate.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::NameKeyType;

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

impl_module_data!(AutoFindHealingUpdateModuleData);

impl AutoFindHealingUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, AUTO_FIND_HEALING_UPDATE_FIELDS)
    }
}

use crate::object::ini_parse::value_after_optional_eq as required_value;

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
