//! Authored module data for HijackerUpdate.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Authored attachment/parachute fields for HijackerUpdate.
#[derive(Clone, Debug, Default)]
pub struct HijackerUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub attach_to_bone: String,
    pub parachute_name: String,
}

impl ModuleData for HijackerUpdateModuleData {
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

impl HijackerUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, HIJACKER_UPDATE_FIELDS)
    }
}

fn first_value_token<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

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
