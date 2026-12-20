//! Authored module data for `FireOCLAfterWeaponCooldownUpdate`.

use crate::weapon::WeaponSlotType;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::upgrade::UpgradeMuxData;
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::UnsignedInt;
use std::any::Any;

#[derive(Clone, Debug)]
pub struct FireOCLAfterWeaponCooldownUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub weapon_slot: WeaponSlotType,
    pub min_shots_required: UnsignedInt,
    pub ocl_lifetime_per_second: UnsignedInt,
    pub ocl_max_frames: UnsignedInt,
    pub ocl: Option<String>,
    pub upgrade_mux_data: UpgradeMuxData,
}

impl Default for FireOCLAfterWeaponCooldownUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            weapon_slot: WeaponSlotType::Primary,
            min_shots_required: 1,
            ocl_lifetime_per_second: 1000,
            ocl_max_frames: 1000,
            ocl: None,
            upgrade_mux_data: UpgradeMuxData::default(),
        }
    }
}

impl ModuleData for FireOCLAfterWeaponCooldownUpdateModuleData {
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

impl FireOCLAfterWeaponCooldownUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, FIRE_OCL_AFTER_WEAPON_COOLDOWN_FIELDS)
    }
}

#[inline]
fn required_value<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

fn parse_weapon_slot(
    _ini: &mut INI,
    data: &mut FireOCLAfterWeaponCooldownUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    let slot = match token.to_ascii_uppercase().as_str() {
        "PRIMARY" | "PRIMARY_WEAPON" => WeaponSlotType::Primary,
        "SECONDARY" | "SECONDARY_WEAPON" => WeaponSlotType::Secondary,
        "TERTIARY" | "TERTIARY_WEAPON" => WeaponSlotType::Tertiary,
        _ => return Err(INIError::InvalidData),
    };
    data.weapon_slot = slot;
    Ok(())
}

fn parse_ocl(
    _ini: &mut INI,
    data: &mut FireOCLAfterWeaponCooldownUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.ocl = (!token.eq_ignore_ascii_case("NONE")).then(|| token.to_string());
    Ok(())
}

fn parse_min_shots(
    _ini: &mut INI,
    data: &mut FireOCLAfterWeaponCooldownUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.min_shots_required = INI::parse_unsigned_int(token)?;
    Ok(())
}

fn parse_ocl_lifetime_per_second(
    _ini: &mut INI,
    data: &mut FireOCLAfterWeaponCooldownUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.ocl_lifetime_per_second = INI::parse_unsigned_int(token)?;
    Ok(())
}

fn parse_ocl_lifetime_max(
    _ini: &mut INI,
    data: &mut FireOCLAfterWeaponCooldownUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.ocl_max_frames = INI::parse_duration_unsigned_int(token)?;
    Ok(())
}

fn parse_triggered_by(
    _ini: &mut INI,
    data: &mut FireOCLAfterWeaponCooldownUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_triggered_by_tokens(tokens)
}

fn parse_conflicts_with(
    _ini: &mut INI,
    data: &mut FireOCLAfterWeaponCooldownUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_conflicts_with_tokens(tokens)
}

fn parse_removes_upgrades(
    _ini: &mut INI,
    data: &mut FireOCLAfterWeaponCooldownUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_removes_upgrades_tokens(tokens)
}

fn parse_requires_all_triggers(
    _ini: &mut INI,
    data: &mut FireOCLAfterWeaponCooldownUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_requires_all_triggers_tokens(tokens)
}

const FIRE_OCL_AFTER_WEAPON_COOLDOWN_FIELDS: &[FieldParse<
    FireOCLAfterWeaponCooldownUpdateModuleData,
>] = &[
    FieldParse {
        token: "WeaponSlot",
        parse: parse_weapon_slot,
    },
    FieldParse {
        token: "OCL",
        parse: parse_ocl,
    },
    FieldParse {
        token: "MinShotsToCreateOCL",
        parse: parse_min_shots,
    },
    FieldParse {
        token: "OCLLifetimePerSecond",
        parse: parse_ocl_lifetime_per_second,
    },
    FieldParse {
        token: "OCLLifetimeMaxCap",
        parse: parse_ocl_lifetime_max,
    },
    FieldParse {
        token: "TriggeredBy",
        parse: parse_triggered_by,
    },
    FieldParse {
        token: "ConflictsWith",
        parse: parse_conflicts_with,
    },
    FieldParse {
        token: "RemovesUpgrades",
        parse: parse_removes_upgrades,
    },
    FieldParse {
        token: "RequiresAllTriggers",
        parse: parse_requires_all_triggers,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ocl_and_weapon_slot_preserve_semantics() {
        let mut data = FireOCLAfterWeaponCooldownUpdateModuleData::default();
        let mut ini = INI::new();

        parse_weapon_slot(&mut ini, &mut data, &["=", "SECONDARY_WEAPON"]).expect("slot");
        assert_eq!(data.weapon_slot, WeaponSlotType::Secondary);

        parse_ocl(&mut ini, &mut data, &["=", "OCL_CooldownBurst"]).expect("ocl");
        assert_eq!(data.ocl.as_deref(), Some("OCL_CooldownBurst"));

        parse_ocl(&mut ini, &mut data, &["NONE"]).expect("none");
        assert!(data.ocl.is_none());
    }
}
