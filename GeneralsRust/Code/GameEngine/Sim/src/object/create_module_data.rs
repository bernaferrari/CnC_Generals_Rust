//! Base and pure-data create-module configuration types moved from
//! `GameLogic/src/object/create/{create_module,grant_upgrade_create,lock_weapon_create,veterancy_gain_create}.rs`.

use std::any::Any;

use crate::object::{ObjectStatusMaskType, VeterancyLevel};
use crate::weapon::WeaponSlotType;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::rts::{AsciiString, SCIENCE_INVALID, ScienceType, get_science_store};
use game_engine::common::thing::module::{BaseModuleData, ModuleData, NameKeyType};

/// Data structure for create modules
#[derive(Debug, Clone)]
pub struct CreateModuleData {
    pub base: BaseModuleData,
}

impl CreateModuleData {
    /// Create new create module data
    pub fn new() -> Self {
        Self {
            base: BaseModuleData::new(),
        }
    }
}

impl Default for CreateModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for CreateModuleData {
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

/// Data structure for GrantUpgradeCreate module
#[derive(Debug, Clone)]
pub struct GrantUpgradeCreateModuleData {
    pub base: CreateModuleData,
    pub upgrade_name: AsciiString,
    pub exempt_status: ObjectStatusMaskType,
}

impl Default for GrantUpgradeCreateModuleData {
    fn default() -> Self {
        Self {
            base: CreateModuleData::new(),
            upgrade_name: AsciiString::new(),
            exempt_status: ObjectStatusMaskType::none(),
        }
    }
}

impl GrantUpgradeCreateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, GRANT_UPGRADE_CREATE_FIELDS)
    }
}

impl ModuleData for GrantUpgradeCreateModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        ModuleData::set_module_tag_name_key(&mut self.base, key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        ModuleData::get_module_tag_name_key(&self.base)
    }
}

fn parse_upgrade_to_grant(
    _ini: &mut INI,
    data: &mut GrantUpgradeCreateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens
        .iter()
        .skip_while(|t| **t == "=")
        .next()
        .ok_or(INIError::InvalidData)?;
    data.upgrade_name = AsciiString::from(token.trim());
    Ok(())
}

fn parse_exempt_status(
    _ini: &mut INI,
    data: &mut GrantUpgradeCreateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let mask =
        ObjectStatusMaskType::parse_tokens(tokens.iter().skip_while(|t| **t == "=").copied())
            .map_err(|_| INIError::InvalidData)?;
    data.exempt_status = mask;
    Ok(())
}

const GRANT_UPGRADE_CREATE_FIELDS: &[FieldParse<GrantUpgradeCreateModuleData>] = &[
    FieldParse {
        token: "UpgradeToGrant",
        parse: parse_upgrade_to_grant,
    },
    FieldParse {
        token: "ExemptStatus",
        parse: parse_exempt_status,
    },
];

/// Data structure for LockWeaponCreate module
#[derive(Debug, Clone)]
pub struct LockWeaponCreateModuleData {
    pub base: CreateModuleData,
    pub slot_to_lock: WeaponSlotType,
}

impl Default for LockWeaponCreateModuleData {
    fn default() -> Self {
        Self {
            base: CreateModuleData::new(),
            slot_to_lock: WeaponSlotType::Primary,
        }
    }
}

impl LockWeaponCreateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, LOCK_WEAPON_CREATE_FIELDS)
    }
}

impl ModuleData for LockWeaponCreateModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        ModuleData::set_module_tag_name_key(&mut self.base, key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        ModuleData::get_module_tag_name_key(&self.base)
    }
}

fn parse_slot_to_lock(
    _ini: &mut INI,
    data: &mut LockWeaponCreateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)?;
    let slot = match token.trim().to_ascii_uppercase().as_str() {
        "PRIMARY" | "PRIMARY_WEAPON" => WeaponSlotType::Primary,
        "SECONDARY" | "SECONDARY_WEAPON" => WeaponSlotType::Secondary,
        "TERTIARY" | "TERTIARY_WEAPON" => WeaponSlotType::Tertiary,
        _ => return Err(INIError::InvalidData),
    };
    data.slot_to_lock = slot;
    Ok(())
}

const LOCK_WEAPON_CREATE_FIELDS: &[FieldParse<LockWeaponCreateModuleData>] = &[FieldParse {
    token: "SlotToLock",
    parse: parse_slot_to_lock,
}];

/// Data structure for VeterancyGainCreate module
#[derive(Debug, Clone)]
pub struct VeterancyGainCreateModuleData {
    pub base: CreateModuleData,
    pub starting_level: VeterancyLevel,
    pub science_required: ScienceType,
}

impl Default for VeterancyGainCreateModuleData {
    fn default() -> Self {
        Self {
            base: CreateModuleData::new(),
            starting_level: VeterancyLevel::Regular,
            science_required: SCIENCE_INVALID,
        }
    }
}

impl VeterancyGainCreateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, VETERANCY_GAIN_CREATE_FIELDS)
    }
}

impl ModuleData for VeterancyGainCreateModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        ModuleData::set_module_tag_name_key(&mut self.base, key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        ModuleData::get_module_tag_name_key(&self.base)
    }
}

fn parse_starting_level(
    _ini: &mut INI,
    data: &mut VeterancyGainCreateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    let level = match token.trim().to_ascii_uppercase().as_str() {
        "REGULAR" => VeterancyLevel::Regular,
        "VETERAN" => VeterancyLevel::Veteran,
        "ELITE" => VeterancyLevel::Elite,
        "HEROIC" => VeterancyLevel::Heroic,
        _ => return Err(INIError::InvalidData),
    };
    data.starting_level = level;
    Ok(())
}

fn parse_science_required(
    ini: &mut INI,
    data: &mut VeterancyGainCreateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    if let Some(sciences) = ini.receiving_science_names() {
        // CPP INI::parseScience -> scanScience -> friend_lookupScience throws
        // for an unknown authored name; do not invent an ID in the module keys.
        data.science_required = sciences
            .science(token.trim())
            .ok_or(INIError::InvalidData)?;
    } else {
        // Explicit standalone compatibility parser retains its application store.
        let store = get_science_store().ok_or(INIError::InvalidData)?;
        data.science_required = store.get_science_from_internal_name(token.trim());
    }
    Ok(())
}

const VETERANCY_GAIN_CREATE_FIELDS: &[FieldParse<VeterancyGainCreateModuleData>] = &[
    FieldParse {
        token: "StartingLevel",
        parse: parse_starting_level,
    },
    FieldParse {
        token: "ScienceRequired",
        parse: parse_science_required,
    },
];
