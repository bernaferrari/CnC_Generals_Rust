//! Authored module data for PoisonedBehavior.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::NameKeyType;

/// Authored timing parameters for PoisonedBehavior.
#[derive(Clone, Debug, Default)]
pub struct PoisonedBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    pub poison_damage_interval: u32,
    pub poison_duration: u32,
}

impl_module_data!(PoisonedBehaviorModuleData);

impl PoisonedBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, POISONED_BEHAVIOR_FIELDS)
    }
}

use crate::object::ini_parse::value_after_optional_eq as required_value;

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
