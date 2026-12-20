//! Shared die-module flag, mux, and base/pure-data module-data types moved from
//! `GameLogic/src/object/die/{mod,create_crate_die,dam_die,upgrade_die}.rs`.

use crate::damage::flag_parsing::{
    parse_death_type_flags_tokens, parse_die_status_bits, parse_veterancy_level_flags_tokens,
};
use crate::damage::{DEATH_TYPE_FLAGS_ALL, DeathType, DeathTypeFlags};
use crate::object::VeterancyLevel;
use crate::object_death::ObjectDeathDieMux;
use bitflags::bitflags;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use std::any::Any;

/// Veterancy level flags for die module filtering.
pub type VeterancyLevelFlags = u32;

/// All veterancy levels enabled.
pub const VETERANCY_LEVEL_FLAGS_ALL: VeterancyLevelFlags = 0xffff_ffff;
pub const VETERANCY_LEVEL_FLAGS_NONE: VeterancyLevelFlags = 0x0000_0000;

/// Check if a veterancy level flag is set.
pub fn get_veterancy_level_flag(flags: VeterancyLevelFlags, level: VeterancyLevel) -> bool {
    let bit = 1u32 << (level as u32);
    (flags & bit) != 0
}

bitflags! {
    /// Object status mask for die module filtering.
    /// Full `ObjectStatusMaskType` width so RIDER3–DEPLOYED (bits 32–44) survive.
    #[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct ObjectStatusMask: u64 {
        const NONE = 0;
        const ALL = u64::MAX;
    }
}

/// Parse object status mask tokens using the shared object-status grammar.
pub fn parse_object_status_mask_tokens(tokens: &[&str]) -> Result<ObjectStatusMask, INIError> {
    parse_die_status_bits(tokens).map(ObjectStatusMask::from_bits_truncate)
}

pub fn parse_die_mux_death_types(
    die_mux_data: &mut DieMuxData,
    tokens: &[&str],
) -> Result<(), INIError> {
    die_mux_data.death_types = parse_death_type_flags_tokens(tokens)?;
    Ok(())
}

pub fn parse_die_mux_veterancy_levels(
    die_mux_data: &mut DieMuxData,
    tokens: &[&str],
) -> Result<(), INIError> {
    die_mux_data.veterancy_levels = parse_veterancy_level_flags_tokens(tokens)?;
    Ok(())
}

pub fn parse_die_mux_exempt_status(
    die_mux_data: &mut DieMuxData,
    tokens: &[&str],
) -> Result<(), INIError> {
    die_mux_data.exempt_status = parse_object_status_mask_tokens(tokens)?;
    Ok(())
}

pub fn parse_die_mux_required_status(
    die_mux_data: &mut DieMuxData,
    tokens: &[&str],
) -> Result<(), INIError> {
    die_mux_data.required_status = parse_object_status_mask_tokens(tokens)?;
    Ok(())
}

macro_rules! die_mux_field_parse {
    ($base:ident $(, $token:expr => $parse:expr )* $(,)?) => {
        &[
            FieldParse {
                token: "DeathTypes",
                parse: |_ini, data, tokens| {
                    parse_die_mux_death_types(&mut data.$base.die_mux_data, tokens)
                },
            },
            FieldParse {
                token: "VeterancyLevels",
                parse: |_ini, data, tokens| {
                    parse_die_mux_veterancy_levels(&mut data.$base.die_mux_data, tokens)
                },
            },
            FieldParse {
                token: "RequiredStatus",
                parse: |_ini, data, tokens| {
                    parse_die_mux_required_status(&mut data.$base.die_mux_data, tokens)
                },
            },
            FieldParse {
                token: "ExemptStatus",
                parse: |_ini, data, tokens| {
                    parse_die_mux_exempt_status(&mut data.$base.die_mux_data, tokens)
                },
            },
            $(
                FieldParse {
                    token: $token,
                    parse: $parse,
                },
            )*
        ]
    };
}

/// Die multiplexer data for filtering when a die module should activate
/// (matches C++ DieMuxData)
#[derive(Debug, Clone)]
pub struct DieMuxData {
    /// Death types this module responds to
    pub death_types: DeathTypeFlags,
    /// Veterancy levels this module responds to
    pub veterancy_levels: VeterancyLevelFlags,
    /// Status bits that exempt object from this die module
    pub exempt_status: ObjectStatusMask,
    /// Status bits required for this die module to activate
    pub required_status: ObjectStatusMask,
}

impl Default for DieMuxData {
    fn default() -> Self {
        Self {
            death_types: DEATH_TYPE_FLAGS_ALL,
            veterancy_levels: VETERANCY_LEVEL_FLAGS_ALL,
            exempt_status: ObjectStatusMask::NONE,
            required_status: ObjectStatusMask::NONE,
        }
    }
}

impl DieMuxData {
    /// Original DieModule.cpp47-66, with the observing owner's actual values.
    /// Both full Core objects and the Main host use this single predicate.
    pub fn is_die_applicable_for_death(
        &self,
        obj_veterancy_level: VeterancyLevel,
        obj_status_bits: ObjectStatusMask,
        death_type: DeathType,
    ) -> bool {
        ObjectDeathDieMux {
            death_types: self.death_types,
            veterancy_levels: self.veterancy_levels,
            exempt_status: self.exempt_status.bits(),
            required_status: self.required_status.bits(),
        }
        .allows(death_type as u8, obj_veterancy_level, obj_status_bits.bits())
    }
}

/// Base data for all die modules (matches C++ DieModuleData)
#[derive(Debug, Clone)]
pub struct DieModuleData {
    pub die_mux_data: DieMuxData,
    pub module_tag_name_key: NameKeyType,
}

impl Default for DieModuleData {
    fn default() -> Self {
        Self {
            die_mux_data: DieMuxData::default(),
            module_tag_name_key: 0,
        }
    }
}

impl ModuleData for DieModuleData {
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

impl DieModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, DIE_MODULE_DATA_FIELDS)
    }
}

fn parse_die_death_types(
    _ini: &mut INI,
    data: &mut DieModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_die_mux_death_types(&mut data.die_mux_data, tokens)
}

fn parse_die_veterancy_levels(
    _ini: &mut INI,
    data: &mut DieModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_die_mux_veterancy_levels(&mut data.die_mux_data, tokens)
}

fn parse_die_exempt_status(
    _ini: &mut INI,
    data: &mut DieModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_die_mux_exempt_status(&mut data.die_mux_data, tokens)
}

fn parse_die_required_status(
    _ini: &mut INI,
    data: &mut DieModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_die_mux_required_status(&mut data.die_mux_data, tokens)
}

pub const DIE_MODULE_DATA_FIELDS: &[FieldParse<DieModuleData>] = &[
    FieldParse {
        token: "DeathTypes",
        parse: parse_die_death_types,
    },
    FieldParse {
        token: "VeterancyLevels",
        parse: parse_die_veterancy_levels,
    },
    FieldParse {
        token: "ExemptStatus",
        parse: parse_die_exempt_status,
    },
    FieldParse {
        token: "RequiredStatus",
        parse: parse_die_required_status,
    },
];

/// Module data for CreateCrateDie
/// (Matches C++ CreateCrateDieModuleData)
#[derive(Debug, Clone)]
pub struct CreateCrateDieModuleData {
    pub base: DieModuleData,
    /// List of crate template names that can be spawned
    pub crate_name_list: Vec<String>,
}

impl Default for CreateCrateDieModuleData {
    fn default() -> Self {
        Self {
            base: DieModuleData::default(),
            crate_name_list: Vec::new(),
        }
    }
}

impl ModuleData for CreateCrateDieModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
}

impl CreateCrateDieModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, CREATE_CRATE_DIE_FIELDS)
    }
}

fn parse_crate_data(
    _ini: &mut INI,
    data: &mut CreateCrateDieModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.crate_name_list.push((*token).to_string());
    Ok(())
}

pub const CREATE_CRATE_DIE_FIELDS: &[FieldParse<CreateCrateDieModuleData>] = die_mux_field_parse!(
    base,
    "CrateData" => parse_crate_data,
);

/// Module data for DamDie
/// (Matches C++ DamDieModuleData)
#[derive(Debug, Clone)]
pub struct DamDieModuleData {
    pub base: DieModuleData,
    // The C++ version has no additional fields - dam-specific logic
    // is handled in the implementation
}

impl Default for DamDieModuleData {
    fn default() -> Self {
        Self {
            base: DieModuleData::default(),
        }
    }
}

impl ModuleData for DamDieModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
}

impl DamDieModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, DAM_DIE_FIELDS)
    }
}

pub const DAM_DIE_FIELDS: &[FieldParse<DamDieModuleData>] = die_mux_field_parse!(base);

/// Module data for UpgradeDie
/// (Matches C++ UpgradeDieModuleData)
#[derive(Debug, Clone)]
pub struct UpgradeDieModuleData {
    pub base: DieModuleData,
    /// Name of the upgrade to remove when this object dies
    pub upgrade_name: AsciiString,
}

impl Default for UpgradeDieModuleData {
    fn default() -> Self {
        Self {
            base: DieModuleData::default(),
            upgrade_name: AsciiString::default(),
        }
    }
}

impl ModuleData for UpgradeDieModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
}

impl UpgradeDieModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, UPGRADE_DIE_FIELDS)
    }
}

fn parse_upgrade_to_remove(
    _ini: &mut INI,
    data: &mut UpgradeDieModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens
        .iter()
        .skip_while(|t| **t == "=")
        .next()
        .ok_or(INIError::InvalidData)?;
    data.upgrade_name = AsciiString::from(token);
    Ok(())
}

// C++ UpgradeDie.h:30 DieModuleData::buildFieldParse then UpgradeToRemove.
pub const UPGRADE_DIE_FIELDS: &[FieldParse<UpgradeDieModuleData>] = die_mux_field_parse!(
    base,
    "UpgradeToRemove" => parse_upgrade_to_remove,
);

/// Module data for KeepObjectDie
/// (matches C++ KeepObjectDieModuleData - no specific fields needed)
#[derive(Clone, Debug, Default)]
pub struct KeepObjectDieModuleData {
    module_tag_name_key: NameKeyType,
}

impl KeepObjectDieModuleData {
    /// Create new module data
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    pub fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl ModuleData for KeepObjectDieModuleData {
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
