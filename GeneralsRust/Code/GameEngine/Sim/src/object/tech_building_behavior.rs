//! Authored module data for `TechBuildingBehavior` moved from
//! `GameLogic/src/object/behavior/tech_building_behavior.rs`.

use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::ini_fx_list::get_fx_list_store;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::UnsignedInt;
use std::any::Any;

/// Module data for TechBuildingBehavior.
#[derive(Debug, Clone)]
pub struct TechBuildingBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    /// FXList name to play when building is owned and updated.
    pub pulse_fx: Option<AsciiString>,
    /// How frequently to play the pulse FX.
    pub pulse_fx_rate: UnsignedInt,
}

impl TechBuildingBehaviorModuleData {
    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
            pulse_fx: None,
            pulse_fx_rate: 0,
        }
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, TECH_BUILDING_BEHAVIOR_FIELDS)
    }
}

impl Default for TechBuildingBehaviorModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for TechBuildingBehaviorModuleData {
    fn as_any(&self) -> &dyn Any {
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
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

pub fn parse_pulse_fx(
    _ini: &mut INI,
    data: &mut TechBuildingBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.pulse_fx = get_fx_list_store()
        .find_fx_list(token)
        .map(|definition| definition.name.clone());
    Ok(())
}

pub fn parse_pulse_fx_rate(
    _ini: &mut INI,
    data: &mut TechBuildingBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.pulse_fx_rate = INI::parse_duration_unsigned_int(token)?;
    Ok(())
}

pub const TECH_BUILDING_BEHAVIOR_FIELDS: &[FieldParse<TechBuildingBehaviorModuleData>] = &[
    FieldParse {
        token: "PulseFX",
        parse: parse_pulse_fx,
    },
    FieldParse {
        token: "PulseFXRate",
        parse: parse_pulse_fx_rate,
    },
];
