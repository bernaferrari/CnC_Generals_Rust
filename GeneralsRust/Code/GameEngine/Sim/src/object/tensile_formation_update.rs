//! Authored module data for `TensileFormationUpdate`.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::NameKeyType;

/// Module data for TensileFormationUpdate.
#[derive(Clone, Debug, Default)]
pub struct TensileFormationUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub enabled: bool,
    pub crack_sound: String,
}

impl_module_data!(TensileFormationUpdateModuleData);

impl TensileFormationUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, TENSILE_FORMATION_UPDATE_FIELDS)
    }
}

fn parse_enabled(
    _ini: &mut INI,
    data: &mut TensileFormationUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.enabled = INI::parse_bool(required_value(tokens)?)?;
    Ok(())
}

fn parse_crack_sound(
    _ini: &mut INI,
    data: &mut TensileFormationUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    if token.eq_ignore_ascii_case("NONE") {
        data.crack_sound.clear();
    } else {
        data.crack_sound = INI::parse_ascii_string(token)?;
    }
    Ok(())
}

use crate::object::ini_parse::value_after_optional_eq as required_value;

pub const TENSILE_FORMATION_UPDATE_FIELDS: &[FieldParse<TensileFormationUpdateModuleData>] = &[
    FieldParse {
        token: "Enabled",
        parse: parse_enabled,
    },
    FieldParse {
        token: "CrackSound",
        parse: parse_crack_sound,
    },
];
