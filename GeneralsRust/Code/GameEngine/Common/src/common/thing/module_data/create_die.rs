//! Pure-`Common` create-module data definitions moved from
//! `GeneralsRust/Code/GameEngine/Sim/src/object/create_module_data.rs`
//! (originally `GameLogic/src/object/create/{create_module,lock_weapon_create}.rs`).

use std::any::Any;

use crate::common::ini::{FieldParse, INI, INIError};
use crate::common::rts::WeaponSlotType;
use crate::common::thing::module::{BaseModuleData, ModuleData, NameKeyType};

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
        ModuleData::set_module_tag_name_key(&mut self.base, key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        ModuleData::get_module_tag_name_key(&self.base)
    }
}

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
