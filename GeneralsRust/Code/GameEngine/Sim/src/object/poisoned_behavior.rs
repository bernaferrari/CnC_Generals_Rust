//! Authored module data for PoisonedBehavior.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Authored timing parameters for PoisonedBehavior.
#[derive(Clone, Debug, Default)]
pub struct PoisonedBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    pub poison_damage_interval: u32,
    pub poison_duration: u32,
}

impl ModuleData for PoisonedBehaviorModuleData {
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

impl PoisonedBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, POISONED_BEHAVIOR_FIELDS)
    }
}

fn required_value<'a>(tokens: &'a [&str]) -> Result<&'a str, INIError> {
    match tokens {
        ["=", value, ..] => Ok(*value),
        [value, ..] if *value != "=" => Ok(*value),
        _ => Err(INIError::InvalidData),
    }
}

pub const POISONED_BEHAVIOR_FIELDS: &[FieldParse<PoisonedBehaviorModuleData>] = &[
    FieldParse {
        token: "PoisonDamageInterval",
        parse: |_ini, data, tokens| {
            data.poison_damage_interval = INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "PoisonDuration",
        parse: |_ini, data, tokens| {
            data.poison_duration = INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
];
