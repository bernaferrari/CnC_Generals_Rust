//! Authored module data for CleanupHazardUpdate.

use crate::weapon::WeaponSlotType;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Authored weapon-slot and scan parameters for `CleanupHazardUpdate`.
#[derive(Clone, Debug)]
pub struct CleanupHazardUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub weapon_slot: WeaponSlotType,
    pub scan_frames: u32,
    pub scan_range: f32,
}

impl Default for CleanupHazardUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            weapon_slot: WeaponSlotType::Primary,
            scan_frames: 0,
            scan_range: 0.0,
        }
    }
}

impl ModuleData for CleanupHazardUpdateModuleData {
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

impl CleanupHazardUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, CLEANUP_HAZARD_UPDATE_FIELDS)
    }
}

fn required_value<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    match tokens {
        ["=", value, ..] => Ok(*value),
        [value, ..] if *value != "=" => Ok(*value),
        _ => Err(INIError::InvalidData),
    }
}

fn parse_weapon_slot(token: &str) -> Result<WeaponSlotType, INIError> {
    match token.to_ascii_uppercase().as_str() {
        "PRIMARY_WEAPON" | "PRIMARY" => Ok(WeaponSlotType::Primary),
        "SECONDARY_WEAPON" | "SECONDARY" => Ok(WeaponSlotType::Secondary),
        "TERTIARY_WEAPON" | "TERTIARY" => Ok(WeaponSlotType::Tertiary),
        _ => Err(INIError::InvalidData),
    }
}

pub const CLEANUP_HAZARD_UPDATE_FIELDS: &[FieldParse<CleanupHazardUpdateModuleData>] = &[
    FieldParse {
        token: "WeaponSlot",
        parse: |_, data, tokens| {
            data.weapon_slot = parse_weapon_slot(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ScanRate",
        parse: |_, data, tokens| {
            data.scan_frames = INI::parse_duration_unsigned_int(required_value(tokens)?)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ScanRange",
        parse: |_, data, tokens| {
            data.scan_range = INI::parse_real(required_value(tokens)?)?;
            Ok(())
        },
    },
];
