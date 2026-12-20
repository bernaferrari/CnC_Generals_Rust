//! Authored module data for SupplyWarehouseCripplingBehavior.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Module data for SupplyWarehouseCripplingBehavior.
#[derive(Debug, Clone, Default)]
pub struct SupplyWarehouseCripplingBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    /// Time since last damage until I can start to heal
    pub self_heal_suppression: u32,
    /// Once I am okay to heal, how often to do so
    pub self_heal_delay: u32,
    /// And how much to heal
    pub self_heal_amount: f32,
}

impl SupplyWarehouseCripplingBehaviorModuleData {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SUPPLY_WAREHOUSE_CRIPPLING_FIELDS)
    }
}

impl ModuleData for SupplyWarehouseCripplingBehaviorModuleData {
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

fn required_value<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    match tokens {
        ["=", value, ..] => Ok(*value),
        [value, ..] if *value != "=" => Ok(*value),
        _ => Err(INIError::InvalidData),
    }
}

pub const SUPPLY_WAREHOUSE_CRIPPLING_FIELDS: &[FieldParse<
    SupplyWarehouseCripplingBehaviorModuleData,
>] = &[
    FieldParse {
        token: "SelfHealSupression",
        parse: |_ini, data, tokens| {
            data.self_heal_suppression = INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "SelfHealDelay",
        parse: |_ini, data, tokens| {
            data.self_heal_delay = INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "SelfHealAmount",
        parse: |_ini, data, tokens| {
            data.self_heal_amount = INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
];
