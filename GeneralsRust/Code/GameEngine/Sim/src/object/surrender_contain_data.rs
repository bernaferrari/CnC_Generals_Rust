//! Authored module data and INI field tables for surrender-era containment
//! behaviors: `POWTruckBehavior`, `PrisonBehavior`, and
//! `PropagandaCenterBehavior`.
//!
//! Moved from `GameLogic/src/object/behavior/{pow_truck,prison,propaganda_center}_behavior.rs`.
//! These structs remain unconditional in `generals-sim`; `GameLogic` keeps its
//! `#[cfg(feature = "allow_surrender")]` re-exports.


use crate::object::open_contain::{OPEN_CONTAIN_FIELDS, OpenContainModuleData};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::rts::AsciiString;
use generals_game_domain::primitives::{Bool, UnsignedInt};

/// Configuration data for `POWTruckBehavior` module.
#[derive(Debug, Clone, Default)]
pub struct POWTruckBehaviorModuleData {
    /// Configuration from parent `OpenContain`.
    pub base: OpenContainModuleData,
}

impl_module_data!(POWTruckBehaviorModuleData, base: base);

impl POWTruckBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        self.base.parse_from_ini(ini)
    }
}

/// Configuration data for `PrisonBehavior` module.
#[derive(Debug, Clone)]
pub struct PrisonBehaviorModuleData {
    /// Configuration from parent `OpenContain`.
    pub base: OpenContainModuleData,
    pub show_prisoners: Bool,
    pub prison_yard_bone_prefix: AsciiString,
}

impl Default for PrisonBehaviorModuleData {
    fn default() -> Self {
        Self {
            base: OpenContainModuleData::default(),
            show_prisoners: false,
            prison_yard_bone_prefix: AsciiString::from(""),
        }
    }
}

impl_module_data!(PrisonBehaviorModuleData, base: base);

use crate::object::ini_parse::value_after_optional_eq as required_value;

pub fn parse_show_prisoners(
    _ini: &mut INI,
    data: &mut PrisonBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.show_prisoners = INI::parse_bool(required_value(tokens)?)?;
    Ok(())
}

pub fn parse_yard_bone_prefix(
    _ini: &mut INI,
    data: &mut PrisonBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.prison_yard_bone_prefix =
        AsciiString::from(INI::parse_ascii_string(required_value(tokens)?)?);
    Ok(())
}

const PRISON_BEHAVIOR_FIELDS: &[FieldParse<PrisonBehaviorModuleData>] = &[
    FieldParse {
        token: "ShowPrisoners",
        parse: parse_show_prisoners,
    },
    FieldParse {
        token: "YardBonePrefix",
        parse: parse_yard_bone_prefix,
    },
];

impl PrisonBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            OPEN_CONTAIN_FIELDS,
            PRISON_BEHAVIOR_FIELDS,
        )
    }
}

/// Configuration data for `PropagandaCenterBehavior` module.
#[derive(Debug, Clone, Default)]
pub struct PropagandaCenterBehaviorModuleData {
    /// Configuration from parent `PrisonBehavior`.
    pub base: PrisonBehaviorModuleData,
    pub brainwash_duration: UnsignedInt,
}

impl_module_data!(PropagandaCenterBehaviorModuleData, base: base);

fn parse_brainwash_duration(
    _ini: &mut INI,
    data: &mut PropagandaCenterBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.brainwash_duration = INI::parse_duration_unsigned_int(token)?;
    Ok(())
}

const PROPAGANDA_CENTER_FIELDS: &[FieldParse<PropagandaCenterBehaviorModuleData>] = &[FieldParse {
    token: "BrainwashDuration",
    parse: parse_brainwash_duration,
}];

impl PropagandaCenterBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_ancestor_fields(
            self,
            |data| &mut data.base,
            |data| &mut data.base,
            OPEN_CONTAIN_FIELDS,
            PRISON_BEHAVIOR_FIELDS,
            PROPAGANDA_CENTER_FIELDS,
        )
    }
}
