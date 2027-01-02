// FILE: special_power_module.rs
// Port of SpecialPowerModule.h and SpecialPowerModule.cpp
// Author: Rust Port
// Desc: Special power module interface and base implementation

use crate::common::AsciiString;
pub(crate) use crate::common::ObjectID as ObjectId;
use crate::common::{KindOf, ObjectStatusMaskType};
use crate::helpers::{TheGameLogic,};
use crate::object::special_power_template::SpecialPowerTemplate;
use crate::object::special_power_template::find_or_create_special_power_template;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, ModuleDataRead};
use std::fmt;
use std::sync::Arc;

/// Module data for special power modules (owned by `generals_sim`).
pub(crate) use generals_sim::object::special_power_data::SpecialPowerModuleData;

/// Parses `SpecialPowerModuleData` and its subclasses using `GameLogic`'s
/// canonical `SpecialPowerStore` so `Arc<SpecialPowerTemplate>` pointer
/// identity (`Arc::ptr_eq`) is preserved across modules and upgrades.
pub(crate) trait SpecialPowerDataParseFromIni {
    fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError>;
}

pub(crate) fn parse_special_power_module_from_ini(
    data: &mut SpecialPowerModuleData,
    ini: &mut INI,
) -> Result<(), INIError> {
    ini.init_from_ini_with_fields(data, SPECIAL_POWER_MODULE_FIELDS)
}

impl SpecialPowerDataParseFromIni for SpecialPowerModuleData {
    fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        parse_special_power_module_from_ini(self, ini)
    }
}

fn parse_special_power_template_field(
    ini: &mut INI,
    data: &mut SpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    let name = AsciiString::from(token);
    data.special_power_template =
        crate::object::special_power_template::special_power_template_from_ini(ini, &name);
    Ok(())
}

pub(crate) const SPECIAL_POWER_MODULE_FIELDS: &[FieldParse<SpecialPowerModuleData>] = &[
    FieldParse {
        token: "SpecialPowerTemplate",
        parse: parse_special_power_template_field,
    },
    FieldParse {
        token: "UpdateModuleStartsAttack",
        parse: generals_sim::object::special_power_data::parse_update_module_starts_attack,
    },
    FieldParse {
        token: "StartsPaused",
        parse: generals_sim::object::special_power_data::parse_starts_paused,
    },
    FieldParse {
        token: "InitiateSound",
        parse: generals_sim::object::special_power_data::parse_initiate_sound,
    },
    FieldParse {
        token: "ScriptedSpecialPowerOnly",
        parse: generals_sim::object::special_power_data::parse_scripted_special_power_only,
    },
];

