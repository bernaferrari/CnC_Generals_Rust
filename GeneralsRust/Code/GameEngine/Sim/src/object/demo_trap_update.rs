//! Authored module data for DemoTrapUpdate.

use crate::kind_of::classic::parse_kind_of_mask;
use crate::weapon::WeaponSlotType;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Authored proximity/detonation parameters for `DemoTrapUpdate`.
#[derive(Clone, Debug)]
pub struct DemoTrapUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub detonation_weapon_name: String,
    pub ignore_kind_of: u128,
    pub manual_mode_weapon_slot: WeaponSlotType,
    pub detonation_weapon_slot: WeaponSlotType,
    pub proximity_mode_weapon_slot: WeaponSlotType,
    pub trigger_detonation_range: f32,
    pub scan_frames: u32,
    pub defaults_to_proximity_mode: bool,
    pub friendly_detonation: bool,
    pub detonate_when_killed: bool,
}

impl Default for DemoTrapUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            detonation_weapon_name: String::new(),
            ignore_kind_of: 0,
            manual_mode_weapon_slot: WeaponSlotType::Primary,
            detonation_weapon_slot: WeaponSlotType::Primary,
            proximity_mode_weapon_slot: WeaponSlotType::Primary,
            trigger_detonation_range: 0.0,
            scan_frames: 0,
            defaults_to_proximity_mode: false,
            friendly_detonation: false,
            detonate_when_killed: false,
        }
    }
}

impl ModuleData for DemoTrapUpdateModuleData {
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

impl DemoTrapUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, DEMO_TRAP_UPDATE_FIELDS)
    }
}

fn parse_default_proximity_mode(
    _ini: &mut INI,
    data: &mut DemoTrapUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.defaults_to_proximity_mode = INI::parse_bool(token)?;
    Ok(())
}

fn parse_weapon_slot(
    _ini: &mut INI,
    out: &mut WeaponSlotType,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    let slot = match token.to_ascii_uppercase().as_str() {
        "PRIMARY" | "PRIMARY_WEAPON" => WeaponSlotType::Primary,
        "SECONDARY" | "SECONDARY_WEAPON" => WeaponSlotType::Secondary,
        "TERTIARY" | "TERTIARY_WEAPON" => WeaponSlotType::Tertiary,
        _ => return Err(INIError::InvalidData),
    };
    *out = slot;
    Ok(())
}

fn parse_detonation_weapon_slot(
    ini: &mut INI,
    data: &mut DemoTrapUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_weapon_slot(ini, &mut data.detonation_weapon_slot, tokens)
}

fn parse_proximity_mode_weapon_slot(
    ini: &mut INI,
    data: &mut DemoTrapUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_weapon_slot(ini, &mut data.proximity_mode_weapon_slot, tokens)
}

fn parse_manual_mode_weapon_slot(
    ini: &mut INI,
    data: &mut DemoTrapUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_weapon_slot(ini, &mut data.manual_mode_weapon_slot, tokens)
}

fn parse_trigger_detonation_range(
    _ini: &mut INI,
    data: &mut DemoTrapUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.trigger_detonation_range = INI::parse_real(token)?;
    Ok(())
}

fn parse_ignore_target_types(
    _ini: &mut INI,
    data: &mut DemoTrapUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.ignore_kind_of = parse_kind_of_mask(tokens);
    Ok(())
}

fn parse_scan_rate(
    _ini: &mut INI,
    data: &mut DemoTrapUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.scan_frames = INI::parse_duration_unsigned_int(token)?;
    Ok(())
}

fn parse_friendly_detonation(
    _ini: &mut INI,
    data: &mut DemoTrapUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.friendly_detonation = INI::parse_bool(token)?;
    Ok(())
}

fn parse_detonation_weapon(
    _ini: &mut INI,
    data: &mut DemoTrapUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens
        .iter()
        .find(|t| **t != "=")
        .ok_or(INIError::InvalidData)?;
    data.detonation_weapon_name = INI::parse_ascii_string(token)?;
    Ok(())
}

fn parse_detonate_when_killed(
    _ini: &mut INI,
    data: &mut DemoTrapUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.detonate_when_killed = INI::parse_bool(token)?;
    Ok(())
}

const DEMO_TRAP_UPDATE_FIELDS: &[FieldParse<DemoTrapUpdateModuleData>] = &[
    FieldParse {
        token: "DefaultProximityMode",
        parse: parse_default_proximity_mode,
    },
    FieldParse {
        token: "DetonationWeaponSlot",
        parse: parse_detonation_weapon_slot,
    },
    FieldParse {
        token: "ProximityModeWeaponSlot",
        parse: parse_proximity_mode_weapon_slot,
    },
    FieldParse {
        token: "ManualModeWeaponSlot",
        parse: parse_manual_mode_weapon_slot,
    },
    FieldParse {
        token: "TriggerDetonationRange",
        parse: parse_trigger_detonation_range,
    },
    FieldParse {
        token: "IgnoreTargetTypes",
        parse: parse_ignore_target_types,
    },
    FieldParse {
        token: "ScanRate",
        parse: parse_scan_rate,
    },
    FieldParse {
        token: "AutoDetonationWithFriendsInvolved",
        parse: parse_friendly_detonation,
    },
    FieldParse {
        token: "DetonationWeapon",
        parse: parse_detonation_weapon,
    },
    FieldParse {
        token: "DetonateWhenKilled",
        parse: parse_detonate_when_killed,
    },
];
