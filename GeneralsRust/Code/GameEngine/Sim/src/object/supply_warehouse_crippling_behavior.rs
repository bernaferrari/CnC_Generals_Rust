//! Authored module data for SupplyWarehouseCripplingBehavior.

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::NameKeyType;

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

impl_module_data!(SupplyWarehouseCripplingBehaviorModuleData);

use crate::object::ini_parse::value_after_optional_eq as required_value;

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
