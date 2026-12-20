//! Authored module data for `FireWeaponWhenDeadBehavior`.

use crate::object::die_module_data::{
    DieMuxData, parse_die_mux_death_types, parse_die_mux_exempt_status,
    parse_die_mux_required_status, parse_die_mux_veterancy_levels,
};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::upgrade::UpgradeMuxData;
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::Bool;
use std::any::Any;

/// FireWeaponWhenDeadBehaviorModuleData - Configuration
/// Matches C++ FireWeaponWhenDeadBehavior.h module data structure
#[derive(Clone, Debug)]
pub struct FireWeaponWhenDeadBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    /// Die conditions. Matches C++ line 69
    pub die_mux_data: DieMuxData,
    /// Upgrade mux data (activation/conflict/removal).
    pub upgrade_mux_data: UpgradeMuxData,
    /// Authored weapon template name to fire on death. Matches C++ line 90
    pub death_weapon: Option<String>,
    /// Whether starts active. Matches C++ line 45
    pub initially_active: Bool,
}

impl Default for FireWeaponWhenDeadBehaviorModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            die_mux_data: DieMuxData::default(),
            upgrade_mux_data: UpgradeMuxData::default(),
            death_weapon: None,
            initially_active: false,
        }
    }
}

impl ModuleData for FireWeaponWhenDeadBehaviorModuleData {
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

impl FireWeaponWhenDeadBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, FIRE_WEAPON_WHEN_DEAD_FIELDS)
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

fn parse_starts_active(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDeadBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.initially_active = INI::parse_bool(token)?;
    Ok(())
}

fn parse_death_weapon(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDeadBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.death_weapon = (!token.eq_ignore_ascii_case("NONE")).then(|| token.to_string());
    Ok(())
}

fn parse_death_types(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDeadBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_die_mux_death_types(&mut data.die_mux_data, tokens)
}

fn parse_veterancy_levels(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDeadBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_die_mux_veterancy_levels(&mut data.die_mux_data, tokens)
}

fn parse_exempt_status(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDeadBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_die_mux_exempt_status(&mut data.die_mux_data, tokens)
}

fn parse_required_status(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDeadBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_die_mux_required_status(&mut data.die_mux_data, tokens)
}

fn parse_triggered_by(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDeadBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_triggered_by_tokens(tokens)
}

fn parse_conflicts_with(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDeadBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_conflicts_with_tokens(tokens)
}

fn parse_removes_upgrades(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDeadBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_removes_upgrades_tokens(tokens)
}

fn parse_requires_all_triggers(
    _ini: &mut INI,
    data: &mut FireWeaponWhenDeadBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_requires_all_triggers_tokens(tokens)
}

const FIRE_WEAPON_WHEN_DEAD_FIELDS: &[FieldParse<FireWeaponWhenDeadBehaviorModuleData>] = &[
    FieldParse {
        token: "StartsActive",
        parse: parse_starts_active,
    },
    FieldParse {
        token: "DeathWeapon",
        parse: parse_death_weapon,
    },
    FieldParse {
        token: "DeathTypes",
        parse: parse_death_types,
    },
    FieldParse {
        token: "VeterancyLevels",
        parse: parse_veterancy_levels,
    },
    FieldParse {
        token: "ExemptStatus",
        parse: parse_exempt_status,
    },
    FieldParse {
        token: "RequiredStatus",
        parse: parse_required_status,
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
    fn parse_death_weapon_stores_name_and_maps_none_case_insensitively() {
        let mut data = FireWeaponWhenDeadBehaviorModuleData::default();
        let mut ini = INI::new();

        parse_death_weapon(&mut ini, &mut data, &["=", "BombDeathWeapon"]).expect("weapon");
        assert_eq!(data.death_weapon.as_deref(), Some("BombDeathWeapon"));

        parse_death_weapon(&mut ini, &mut data, &["nOnE"]).expect("none");
        assert!(data.death_weapon.is_none());
    }

    #[test]
    fn parse_triggered_by_replaces_previous_activation_names() {
        let mut data = FireWeaponWhenDeadBehaviorModuleData::default();
        let mut ini = INI::new();

        parse_triggered_by(&mut ini, &mut data, &["=", "Upgrade_A", "Upgrade_B"]).expect("first");
        parse_triggered_by(&mut ini, &mut data, &["Upgrade_C"]).expect("second");

        let names: Vec<&str> = data
            .upgrade_mux_data
            .definition
            .activation_upgrade_names
            .iter()
            .map(|n| n.as_str())
            .collect();
        assert_eq!(names, vec!["Upgrade_C"]);
    }
}
