//! Authored module data for HijackerUpdate.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::NameKeyType;

/// Authored attachment/parachute fields for HijackerUpdate.
#[derive(Clone, Debug, Default)]
pub struct HijackerUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub attach_to_bone: String,
    pub parachute_name: String,
}

impl_module_data!(HijackerUpdateModuleData);

impl HijackerUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, HIJACKER_UPDATE_FIELDS)
    }
}

use crate::object::ini_parse::first_non_eq_token as first_value_token;

const HIJACKER_UPDATE_FIELDS: &[FieldParse<HijackerUpdateModuleData>] = &[
    FieldParse {
        token: "AttachToTargetBone",
        parse: |_ini, data, tokens| {
            data.attach_to_bone = first_value_token(tokens)?.to_string();
            Ok(())
        },
    },
    FieldParse {
        token: "ParachuteName",
        parse: |_ini, data, tokens| {
            data.parachute_name = first_value_token(tokens)?.to_string();
            Ok(())
        },
    },
];
